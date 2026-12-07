#![windows_subsystem = "windows"]

mod audio;
mod autostart;
mod config;
mod glass;
mod hotkey;
mod memory;
mod offline;
mod overlay;
mod paste;
mod settings_ui;
mod stt;
mod tray;

use audio::AudioRecorder;
use config::{AppConfig, Language, Provider};
use hotkey::{HotkeyHook, WM_APP_HOTKEY_DOWN, WM_APP_HOTKEY_UP};
use overlay::{FloatingOverlay, OverlayStatus};
use settings_ui::WM_APP_SETTINGS_SAVED;
use std::cell::RefCell;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::sync::Mutex;
use std::thread;
use tray::{
    TrayIcon, ID_AUTOSTART, ID_HISTORY_BASE, ID_LANG_AUTO, ID_LANG_ENGLISH, ID_LANG_SINHALA,
    ID_PROV_BUILTIN, ID_PROV_CUSTOM, ID_PROV_GEMINI, ID_PROV_GROQ, ID_QUIT, ID_SETTINGS,
    WM_APP_TRAY,
};
use windows_sys::Win32::Foundation::{
    GetLastError, ERROR_ALREADY_EXISTS, HWND, LPARAM, LRESULT, WPARAM,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::Controls::{
    InitCommonControlsEx, ICC_STANDARD_CLASSES, INITCOMMONCONTROLSEX,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, KillTimer,
    MessageBoxW, PostMessageW, PostQuitMessage, RegisterClassExW, SetTimer, TranslateMessage,
    MB_ICONINFORMATION, MB_OK, MSG, WM_APP, WM_COMMAND, WM_DESTROY, WM_LBUTTONDBLCLK,
    WM_RBUTTONUP, WM_TIMER, WNDCLASSEXW,
};

const WM_APP_STT_DONE: u32 = WM_APP + 15;
const WM_APP_STT_PROGRESS: u32 = WM_APP + 16;
const TIMER_TRIM_MEM: usize = 901;

static STT_RESULT: Mutex<Option<Result<String, String>>> = Mutex::new(None);
static STT_PROGRESS: Mutex<Option<String>> = Mutex::new(None);

struct AppState {
    hwnd: HWND,
    cfg: AppConfig,
    tray: Option<TrayIcon>,
    overlay: Option<FloatingOverlay>,
    _hook: Option<HotkeyHook>,
    recorder: Option<AudioRecorder>,
    is_transcribing: bool,
    history: Vec<String>,
}

thread_local! {
    static APP: RefCell<Option<AppState>> = const { RefCell::new(None) };
}

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

fn main() {
    // Prevent multiple instances
    let mutex_name = to_wide("Global\\SvaraVttSingleInstanceMutex");
    let _mutex = unsafe { CreateMutexW(std::ptr::null(), 1, mutex_name.as_ptr()) };
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        unsafe {
            MessageBoxW(
                std::ptr::null_mut(),
                to_wide("Svara is already running in your system tray.").as_ptr(),
                to_wide("Svara").as_ptr(),
                MB_OK | MB_ICONINFORMATION,
            );
        }
        return;
    }

    let icc = INITCOMMONCONTROLSEX {
        dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32,
        dwICC: ICC_STANDARD_CLASSES,
    };
    unsafe {
        InitCommonControlsEx(&icc);
    }

    let mut cfg = AppConfig::load();
    cfg.auto_start = autostart::is_autostart_enabled();

    let class_name = to_wide("SvaraHiddenMessageWindow");
    let hinstance = unsafe { GetModuleHandleW(std::ptr::null()) };
    let wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        style: 0,
        lpfnWndProc: Some(main_wnd_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinstance,
        hIcon: std::ptr::null_mut(),
        hCursor: std::ptr::null_mut(),
        hbrBackground: std::ptr::null_mut(),
        lpszMenuName: std::ptr::null(),
        lpszClassName: class_name.as_ptr(),
        hIconSm: std::ptr::null_mut(),
    };
    unsafe {
        RegisterClassExW(&wc);
    }

    let hwnd = unsafe {
        CreateWindowExW(
            0,
            class_name.as_ptr(),
            to_wide("Svara").as_ptr(),
            0,
            0,
            0,
            0,
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinstance,
            std::ptr::null(),
        )
    };
    if hwnd.is_null() {
        return;
    }

    let tray = TrayIcon::create(hwnd, &cfg).ok();
    let overlay = FloatingOverlay::create().ok();
    let hook = HotkeyHook::install(hwnd, cfg.hotkey).ok();

    APP.with(|cell| {
        *cell.borrow_mut() = Some(AppState {
            hwnd,
            cfg,
            tray,
            overlay,
            _hook: hook,
            recorder: None,
            is_transcribing: false,
            history: Vec::with_capacity(10),
        });
    });

    // Install-and-play: never force Settings open on startup!
    // Trim working set after Windows finishes tray registration.
    unsafe {
        SetTimer(hwnd, TIMER_TRIM_MEM, 1200, None);
    }

    let mut msg: MSG = unsafe { std::mem::zeroed() };
    unsafe {
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    APP.with(|cell| {
        *cell.borrow_mut() = None;
    });
}

unsafe extern "system" fn main_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_APP_TRAY => {
            let ev = (lparam & 0xFFFF) as u32;
            if ev == WM_RBUTTONUP {
                APP.with(|cell| {
                    if let Some(app) = cell.borrow().as_ref() {
                        if let Some(tray) = &app.tray {
                            tray.show_context_menu(&app.cfg, &app.history);
                        }
                    }
                });
            } else if ev == WM_LBUTTONDBLCLK {
                APP.with(|cell| {
                    if let Some(app) = cell.borrow().as_ref() {
                        settings_ui::open_settings(app.hwnd, app.cfg.clone());
                    }
                });
            }
            0
        }
        WM_COMMAND => {
            let id = wparam & 0xFFFF;
            handle_menu_command(id);
            0
        }
        WM_APP_HOTKEY_DOWN => {
            handle_hotkey_down();
            0
        }
        WM_APP_HOTKEY_UP => {
            handle_hotkey_up();
            0
        }
        WM_APP_STT_PROGRESS => {
            if let Some(status_text) = STT_PROGRESS.lock().ok().and_then(|mut s| s.take()) {
                APP.with(|cell| {
                    if let Some(app) = cell.borrow().as_ref() {
                        if app.cfg.show_overlay {
                            if let Some(ov) = &app.overlay {
                                ov.show(OverlayStatus::Transcribing, &status_text, None);
                            }
                        }
                    }
                });
            }
            0
        }
        WM_APP_STT_DONE => {
            handle_stt_done();
            0
        }
        WM_APP_SETTINGS_SAVED => {
            if let Some(new_cfg) = settings_ui::take_saved_config() {
                APP.with(|cell| {
                    if let Some(app) = cell.borrow_mut().as_mut() {
                        let _ = autostart::set_autostart(new_cfg.auto_start);
                        hotkey::set_preset(new_cfg.hotkey);
                        app.cfg = new_cfg;
                        let _ = app.cfg.save();
                        if let Some(tray) = &app.tray {
                            tray.update_tooltip(&app.cfg, "Ready");
                        }
                    }
                });
                SetTimer(hwnd, TIMER_TRIM_MEM, 800, None);
            }
            0
        }
        WM_TIMER => {
            if wparam == TIMER_TRIM_MEM {
                KillTimer(hwnd, TIMER_TRIM_MEM);
                memory::trim_working_set();
            }
            0
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn handle_menu_command(id: usize) {
    APP.with(|cell| {
        let mut borrow = cell.borrow_mut();
        let Some(app) = borrow.as_mut() else { return };

        match id {
            ID_LANG_AUTO => {
                app.cfg.language = Language::Auto;
                let _ = app.cfg.save();
                if let Some(t) = &app.tray {
                    t.update_tooltip(&app.cfg, "Ready");
                }
            }
            ID_LANG_SINHALA => {
                app.cfg.language = Language::Sinhala;
                let _ = app.cfg.save();
                if let Some(t) = &app.tray {
                    t.update_tooltip(&app.cfg, "Ready");
                }
            }
            ID_LANG_ENGLISH => {
                app.cfg.language = Language::English;
                let _ = app.cfg.save();
                if let Some(t) = &app.tray {
                    t.update_tooltip(&app.cfg, "Ready");
                }
            }
            ID_PROV_BUILTIN => {
                app.cfg.provider = Provider::BuiltInFree;
                let _ = app.cfg.save();
            }
            ID_PROV_GROQ => {
                app.cfg.provider = Provider::Groq;
                let _ = app.cfg.save();
                if !app.cfg.has_active_credentials() {
                    settings_ui::open_settings(app.hwnd, app.cfg.clone());
                }
            }
            ID_PROV_GEMINI => {
                app.cfg.provider = Provider::Gemini;
                let _ = app.cfg.save();
                if !app.cfg.has_active_credentials() {
                    settings_ui::open_settings(app.hwnd, app.cfg.clone());
                }
            }
            ID_PROV_CUSTOM => {
                app.cfg.provider = Provider::CustomOpenAi;
                let _ = app.cfg.save();
            }
            ID_AUTOSTART => {
                app.cfg.auto_start = !app.cfg.auto_start;
                let _ = autostart::set_autostart(app.cfg.auto_start);
                let _ = app.cfg.save();
            }
            ID_SETTINGS => {
                settings_ui::open_settings(app.hwnd, app.cfg.clone());
            }
            ID_QUIT => unsafe {
                DestroyWindow(app.hwnd);
            },
            x if x >= ID_HISTORY_BASE && x < ID_HISTORY_BASE + 20 => {
                let idx = x - ID_HISTORY_BASE;
                if let Some(text) = app.history.get(idx) {
                    let _ = paste::copy_to_clipboard(text);
                    if app.cfg.show_overlay {
                        if let Some(ov) = &app.overlay {
                            ov.show(OverlayStatus::Success, "Copied ✓", Some(1100));
                        }
                    }
                }
            }
            _ => {}
        }
    });
}

fn handle_hotkey_down() {
    APP.with(|cell| {
        let mut borrow = cell.borrow_mut();
        let Some(app) = borrow.as_mut() else { return };

        if app.recorder.is_some() || app.is_transcribing {
            return;
        }

        if !app.cfg.has_active_credentials() {
            if app.cfg.show_overlay {
                if let Some(ov) = &app.overlay {
                    ov.show(OverlayStatus::Error, "Set API Key", Some(2200));
                }
            }
            if app.cfg.play_chime {
                audio::play_chime_error();
            }
            settings_ui::open_settings(app.hwnd, app.cfg.clone());
            return;
        }

        match AudioRecorder::start() {
            Ok(rec) => {
                app.recorder = Some(rec);
                if app.cfg.play_chime {
                    audio::play_chime_start();
                }
                if let Some(tray) = &app.tray {
                    tray.update_tooltip(&app.cfg, "Listening...");
                }
                if app.cfg.show_overlay {
                    if let Some(ov) = &app.overlay {
                        ov.show(OverlayStatus::Recording, app.cfg.language.short_label(), None);
                    }
                }
            }
            Err(e) => {
                if app.cfg.play_chime {
                    audio::play_chime_error();
                }
                if app.cfg.show_overlay {
                    if let Some(ov) = &app.overlay {
                        ov.show(OverlayStatus::Error, &e, Some(2500));
                    }
                }
            }
        }
    });
}

fn handle_hotkey_up() {
    APP.with(|cell| {
        let mut borrow = cell.borrow_mut();
        let Some(app) = borrow.as_mut() else { return };

        let Some(rec) = app.recorder.take() else {
            return;
        };

        if app.cfg.play_chime {
            audio::play_chime_stop();
        }

        match rec.stop() {
            Ok((wav_bytes, duration_secs, rms)) => {
                if duration_secs < 0.25 || rms < 0.002 {
                    if let Some(ov) = &app.overlay {
                        ov.hide();
                    }
                    if let Some(tray) = &app.tray {
                        tray.update_tooltip(&app.cfg, "Ready");
                    }
                    memory::trim_working_set();
                    return;
                }

                app.is_transcribing = true;
                if let Some(tray) = &app.tray {
                    tray.update_tooltip(&app.cfg, "Transcribing...");
                }
                if app.cfg.show_overlay {
                    if let Some(ov) = &app.overlay {
                        ov.show(OverlayStatus::Transcribing, "Thinking...", None);
                    }
                }

                let cfg_clone = app.cfg.clone();
                let hwnd_raw = app.hwnd as isize;
                thread::spawn(move || {
                    let res = stt::transcribe(&cfg_clone, &wav_bytes, |status| {
                        if let Ok(mut slot) = STT_PROGRESS.lock() {
                            *slot = Some(status.to_string());
                        }
                        unsafe {
                            PostMessageW(hwnd_raw as HWND, WM_APP_STT_PROGRESS, 0, 0);
                        }
                    });
                    if let Ok(mut slot) = STT_RESULT.lock() {
                        *slot = Some(res);
                    }
                    unsafe {
                        PostMessageW(hwnd_raw as HWND, WM_APP_STT_DONE, 0, 0);
                    }
                });
            }
            Err(e) => {
                if app.cfg.show_overlay {
                    if let Some(ov) = &app.overlay {
                        ov.show(OverlayStatus::Error, &e, Some(2500));
                    }
                }
                if let Some(tray) = &app.tray {
                    tray.update_tooltip(&app.cfg, "Ready");
                }
                memory::trim_working_set();
            }
        }
    });
}

fn handle_stt_done() {
    let result = STT_RESULT.lock().ok().and_then(|mut s| s.take());

    APP.with(|cell| {
        let mut borrow = cell.borrow_mut();
        let Some(app) = borrow.as_mut() else { return };
        app.is_transcribing = false;

        if let Some(tray) = &app.tray {
            tray.update_tooltip(&app.cfg, "Ready");
        }

        match result {
            Some(Ok(text)) if !text.is_empty() => {
                hotkey::set_enabled(false);
                let paste_res = paste::paste_text(&text, app.cfg.restore_clipboard);
                hotkey::set_enabled(true);

                app.history.insert(0, text);
                app.history.truncate(10);

                if app.cfg.show_overlay {
                    if let Some(ov) = &app.overlay {
                        match paste_res {
                            Ok(()) => ov.show(OverlayStatus::Success, "Pasted ✓", Some(850)),
                            Err(e) => ov.show(OverlayStatus::Error, &e, Some(2200)),
                        }
                    }
                }
            }
            Some(Ok(_)) => {
                if let Some(ov) = &app.overlay {
                    ov.hide();
                }
            }
            Some(Err(err)) => {
                if app.cfg.play_chime {
                    audio::play_chime_error();
                }
                if app.cfg.show_overlay {
                    if let Some(ov) = &app.overlay {
                        ov.show(OverlayStatus::Error, &err, Some(3000));
                    }
                }
            }
            None => {
                if let Some(ov) = &app.overlay {
                    ov.hide();
                }
            }
        }
    });

    memory::trim_working_set();
}
