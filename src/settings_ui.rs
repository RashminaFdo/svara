use crate::config::{AppConfig, HotkeyPreset, Language, Provider};
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::sync::Mutex;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    CreateFontW, DeleteObject, COLOR_WINDOW, HFONT, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS,
    DEFAULT_CHARSET, DEFAULT_PITCH, FF_SWISS, FW_NORMAL, FW_SEMIBOLD, OUT_DEFAULT_PRECIS,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetSystemMetrics, GetWindowTextLengthW,
    GetWindowTextW, LoadImageW, PostMessageW, RegisterClassExW, SendMessageW, SetForegroundWindow,
    SetWindowTextW, ShowWindow, BM_GETCHECK, BM_SETCHECK, BS_AUTOCHECKBOX, BS_DEFPUSHBUTTON,
    BS_PUSHBUTTON, CBS_DROPDOWNLIST, CB_ADDSTRING, CB_GETCURSEL, CB_SETCURSEL, CBN_SELCHANGE,
    CS_HREDRAW, CS_VREDRAW, ES_AUTOHSCROLL, ES_PASSWORD, HICON, IMAGE_ICON,
    LR_DEFAULTSIZE, SM_CXSCREEN, SM_CYSCREEN, SW_SHOW, WM_APP, WM_CLOSE, WM_COMMAND, WM_DESTROY,
    WM_SETFONT, WNDCLASSEXW, WS_BORDER, WS_CAPTION, WS_CHILD, WS_EX_CLIENTEDGE, WS_OVERLAPPED,
    WS_SYSMENU, WS_TABSTOP, WS_VISIBLE, WS_VSCROLL,
};

pub const WM_APP_SETTINGS_SAVED: u32 = WM_APP + 20;

const IDC_PROVIDER: isize = 201;
const IDC_API_KEY: isize = 202;
const IDC_SHOW_KEY: isize = 203;
const IDC_GET_KEY: isize = 204;
const IDC_MODEL: isize = 205;
const IDC_ENDPOINT_LABEL: isize = 206;
const IDC_ENDPOINT: isize = 207;
const IDC_LANGUAGE: isize = 208;
const IDC_HOTKEY: isize = 209;
const IDC_AUTOSTART: isize = 210;
const IDC_OVERLAY: isize = 211;
const IDC_CHIME: isize = 212;
const IDC_RESTORE_CLIP: isize = 213;
const IDC_SAVE: isize = 214;
const IDC_CANCEL: isize = 215;

const EM_SETPASSWORDCHAR: u32 = 0x00CC;
const BST_CHECKED: usize = 1;
const BST_UNCHECKED: usize = 0;

struct SettingsState {
    hwnd: Option<HWND>,
    parent_hwnd: HWND,
    cfg: AppConfig,
    font_normal: HFONT,
    font_bold: HFONT,
    ctrl_provider: HWND,
    ctrl_api_key: HWND,
    ctrl_show_key: HWND,
    ctrl_get_key: HWND,
    ctrl_model: HWND,
    ctrl_endpoint_label: HWND,
    ctrl_endpoint: HWND,
    ctrl_language: HWND,
    ctrl_hotkey: HWND,
    ctrl_autostart: HWND,
    ctrl_overlay: HWND,
    ctrl_chime: HWND,
    ctrl_restore_clip: HWND,
    show_key: bool,
    active_provider: Provider,
}

unsafe impl Send for SettingsState {}

static SETTINGS_STATE: Mutex<Option<SettingsState>> = Mutex::new(None);
static SAVED_CONFIG: Mutex<Option<AppConfig>> = Mutex::new(None);

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

pub fn take_saved_config() -> Option<AppConfig> {
    SAVED_CONFIG.lock().ok().and_then(|mut g| g.take())
}

pub fn open_settings(parent_hwnd: HWND, cfg: AppConfig) {
    if let Ok(guard) = SETTINGS_STATE.lock() {
        if let Some(st) = guard.as_ref() {
            if let Some(hwnd) = st.hwnd {
                unsafe {
                    ShowWindow(hwnd, SW_SHOW);
                    SetForegroundWindow(hwnd);
                }
                return;
            }
        }
    }

    let class_name = to_wide("SvaraSettingsWindowClass");
    let hinstance = unsafe { GetModuleHandleW(std::ptr::null()) };
    let hicon = unsafe {
        LoadImageW(
            hinstance,
            1usize as *const u16,
            IMAGE_ICON,
            32,
            32,
            LR_DEFAULTSIZE,
        ) as HICON
    };

    let wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(settings_wnd_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinstance,
        hIcon: hicon,
        hCursor: std::ptr::null_mut(),
        hbrBackground: (COLOR_WINDOW + 1) as _,
        lpszMenuName: std::ptr::null(),
        lpszClassName: class_name.as_ptr(),
        hIconSm: hicon,
    };

    unsafe {
        RegisterClassExW(&wc);
    }

    let win_w = 490;
    let win_h = 520;
    let screen_w = unsafe { GetSystemMetrics(SM_CXSCREEN) };
    let screen_h = unsafe { GetSystemMetrics(SM_CYSCREEN) };
    let x = (screen_w - win_w) / 2;
    let y = (screen_h - win_h) / 2;

    let hwnd = unsafe {
        CreateWindowExW(
            0,
            class_name.as_ptr(),
            to_wide("Svara — Settings").as_ptr(),
            WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU,
            x,
            y,
            win_w,
            win_h,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinstance,
            std::ptr::null(),
        )
    };

    if hwnd.is_null() {
        return;
    }

    let font_normal = create_font(-14, FW_NORMAL as i32);
    let font_bold = create_font(-14, FW_SEMIBOLD as i32);

    let x_pad = 22;
    let full_w = 430;
    let mut y_cur = 18;

    // Speech Engine
    create_label(hwnd, hinstance, font_bold, "Speech Engine (Free Tier Supported)", x_pad, y_cur, full_w, 20);
    y_cur += 22;
    let ctrl_provider = create_combobox(hwnd, hinstance, font_normal, IDC_PROVIDER, x_pad, y_cur, full_w, 160);
    combo_add(ctrl_provider, Provider::Groq.display_name());
    combo_add(ctrl_provider, Provider::Gemini.display_name());
    combo_add(ctrl_provider, Provider::CustomOpenAi.display_name());
    combo_select(ctrl_provider, cfg.provider.to_index());
    y_cur += 36;

    // API Key
    create_label(hwnd, hinstance, font_bold, "API Key", x_pad, y_cur, 150, 20);
    let ctrl_get_key = create_button(
        hwnd,
        hinstance,
        font_normal,
        "Get Free API Key ↗",
        IDC_GET_KEY,
        x_pad + full_w - 140,
        y_cur - 3,
        140,
        24,
        false,
    );
    y_cur += 24;
    let ctrl_api_key = create_edit(hwnd, hinstance, font_normal, IDC_API_KEY, x_pad, y_cur, full_w - 72, 26, true);
    let ctrl_show_key = create_button(
        hwnd,
        hinstance,
        font_normal,
        "Show",
        IDC_SHOW_KEY,
        x_pad + full_w - 64,
        y_cur,
        64,
        26,
        false,
    );
    y_cur += 36;

    // Model
    create_label(hwnd, hinstance, font_bold, "Model", x_pad, y_cur, 200, 20);
    y_cur += 22;
    let ctrl_model = create_edit(hwnd, hinstance, font_normal, IDC_MODEL, x_pad, y_cur, full_w, 26, false);
    y_cur += 36;

    // Custom Endpoint URL (only enabled for CustomOpenAi)
    let ctrl_endpoint_label = create_label_id(
        hwnd,
        hinstance,
        font_bold,
        "Custom Endpoint URL (for Custom Engine)",
        IDC_ENDPOINT_LABEL,
        x_pad,
        y_cur,
        full_w,
        20,
    );
    y_cur += 22;
    let ctrl_endpoint = create_edit(hwnd, hinstance, font_normal, IDC_ENDPOINT, x_pad, y_cur, full_w, 26, false);
    set_window_text(ctrl_endpoint, &cfg.custom_endpoint);
    y_cur += 38;

    // Language & Hotkey side by side
    let half_w = (full_w - 16) / 2;
    create_label(hwnd, hinstance, font_bold, "Default Language", x_pad, y_cur, half_w, 20);
    create_label(hwnd, hinstance, font_bold, "Push-to-Talk Hotkey", x_pad + half_w + 16, y_cur, half_w, 20);
    y_cur += 22;

    let ctrl_language = create_combobox(hwnd, hinstance, font_normal, IDC_LANGUAGE, x_pad, y_cur, half_w, 140);
    combo_add(ctrl_language, "Auto (Sinhala + English)");
    combo_add(ctrl_language, "සිංහල (Sinhala)");
    combo_add(ctrl_language, "English");
    combo_select(ctrl_language, cfg.language.to_index());

    let ctrl_hotkey = create_combobox(
        hwnd,
        hinstance,
        font_normal,
        IDC_HOTKEY,
        x_pad + half_w + 16,
        y_cur,
        half_w,
        200,
    );
    for idx in 0..6 {
        combo_add(ctrl_hotkey, HotkeyPreset::from_index(idx).display_name());
    }
    combo_select(ctrl_hotkey, cfg.hotkey.to_index());
    y_cur += 40;

    // Checkboxes
    let ctrl_autostart = create_checkbox(hwnd, hinstance, font_normal, "Start Svara automatically with Windows", IDC_AUTOSTART, x_pad, y_cur, full_w, 22, cfg.auto_start);
    y_cur += 26;
    let ctrl_overlay = create_checkbox(hwnd, hinstance, font_normal, "Show floating recording indicator pill", IDC_OVERLAY, x_pad, y_cur, full_w, 22, cfg.show_overlay);
    y_cur += 26;
    let ctrl_chime = create_checkbox(hwnd, hinstance, font_normal, "Play subtle audio chime on start/stop", IDC_CHIME, x_pad, y_cur, full_w, 22, cfg.play_chime);
    y_cur += 26;
    let ctrl_restore_clip = create_checkbox(hwnd, hinstance, font_normal, "Restore previous clipboard content after pasting", IDC_RESTORE_CLIP, x_pad, y_cur, full_w, 22, cfg.restore_clipboard);
    y_cur += 36;

    // Save / Cancel buttons
    create_button(hwnd, hinstance, font_bold, "Save Settings", IDC_SAVE, x_pad + full_w - 220, y_cur, 115, 32, true);
    create_button(hwnd, hinstance, font_normal, "Cancel", IDC_CANCEL, x_pad + full_w - 95, y_cur, 95, 32, false);

    let active_provider = cfg.provider;
    let state = SettingsState {
        hwnd: Some(hwnd),
        parent_hwnd,
        cfg,
        font_normal,
        font_bold,
        ctrl_provider,
        ctrl_api_key,
        ctrl_show_key,
        ctrl_get_key,
        ctrl_model,
        ctrl_endpoint_label,
        ctrl_endpoint,
        ctrl_language,
        ctrl_hotkey,
        ctrl_autostart,
        ctrl_overlay,
        ctrl_chime,
        ctrl_restore_clip,
        show_key: false,
        active_provider,
    };

    populate_provider_fields(&state, active_provider);

    if let Ok(mut guard) = SETTINGS_STATE.lock() {
        *guard = Some(state);
    }

    unsafe {
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
    }
}

fn stash_provider_fields(st: &mut SettingsState) {
    let key = get_window_text(st.ctrl_api_key);
    let model = get_window_text(st.ctrl_model);
    let endpoint = get_window_text(st.ctrl_endpoint);
    match st.active_provider {
        Provider::Groq => {
            st.cfg.groq_api_key = key;
            st.cfg.groq_model = model;
        }
        Provider::Gemini => {
            st.cfg.gemini_api_key = key;
            st.cfg.gemini_model = model;
        }
        Provider::CustomOpenAi => {
            st.cfg.custom_api_key = key;
            st.cfg.custom_model = model;
            st.cfg.custom_endpoint = endpoint;
        }
    }
}

fn populate_provider_fields(st: &SettingsState, provider: Provider) {
    let (key, model, show_endpoint) = match provider {
        Provider::Groq => (&st.cfg.groq_api_key, &st.cfg.groq_model, false),
        Provider::Gemini => (&st.cfg.gemini_api_key, &st.cfg.gemini_model, false),
        Provider::CustomOpenAi => (&st.cfg.custom_api_key, &st.cfg.custom_model, true),
    };
    set_window_text(st.ctrl_api_key, key);
    set_window_text(st.ctrl_model, model);
    set_window_text(st.ctrl_endpoint, &st.cfg.custom_endpoint);
    unsafe {
        windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow(
            st.ctrl_endpoint,
            if show_endpoint { 1 } else { 0 },
        );
        windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow(
            st.ctrl_endpoint_label,
            if show_endpoint { 1 } else { 0 },
        );
        let btn_text = match provider {
            Provider::Groq => "Get Free Groq Key ↗",
            Provider::Gemini => "Get Free Gemini Key ↗",
            Provider::CustomOpenAi => "Local Whisper Docs ↗",
        };
        set_window_text(st.ctrl_get_key, btn_text);
    }
}

unsafe extern "system" fn settings_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_COMMAND => {
            let id = (wparam & 0xFFFF) as isize;
            let notif = ((wparam >> 16) & 0xFFFF) as u32;

            if id == IDC_PROVIDER && notif == CBN_SELCHANGE {
                if let Ok(mut guard) = SETTINGS_STATE.lock() {
                    if let Some(st) = guard.as_mut() {
                        stash_provider_fields(st);
                        let idx = combo_get_sel(st.ctrl_provider);
                        st.active_provider = Provider::from_index(idx);
                        populate_provider_fields(st, st.active_provider);
                    }
                }
                return 0;
            }

            if id == IDC_SHOW_KEY {
                if let Ok(mut guard) = SETTINGS_STATE.lock() {
                    if let Some(st) = guard.as_mut() {
                        st.show_key = !st.show_key;
                        let ch = if st.show_key { 0usize } else { '•' as usize };
                        SendMessageW(st.ctrl_api_key, EM_SETPASSWORDCHAR, ch, 0);
                        set_window_text(st.ctrl_show_key, if st.show_key { "Hide" } else { "Show" });
                        windows_sys::Win32::Graphics::Gdi::InvalidateRect(st.ctrl_api_key, std::ptr::null(), 1);
                    }
                }
                return 0;
            }

            if id == IDC_GET_KEY {
                let url = if let Ok(guard) = SETTINGS_STATE.lock() {
                    match guard.as_ref().map(|s| s.active_provider).unwrap_or(Provider::Groq) {
                        Provider::Groq => "https://console.groq.com/keys",
                        Provider::Gemini => "https://aistudio.google.com/apikey",
                        Provider::CustomOpenAi => "https://github.com/ggml-org/whisper.cpp",
                    }
                } else {
                    "https://console.groq.com/keys"
                };
                ShellExecuteW(
                    std::ptr::null_mut(),
                    to_wide("open").as_ptr(),
                    to_wide(url).as_ptr(),
                    std::ptr::null(),
                    std::ptr::null(),
                    SW_SHOW,
                );
                return 0;
            }

            if id == IDC_SAVE {
                let mut parent = std::ptr::null_mut();
                if let Ok(mut guard) = SETTINGS_STATE.lock() {
                    if let Some(st) = guard.as_mut() {
                        stash_provider_fields(st);
                        st.cfg.provider = st.active_provider;
                        st.cfg.language = Language::from_index(combo_get_sel(st.ctrl_language));
                        st.cfg.hotkey = HotkeyPreset::from_index(combo_get_sel(st.ctrl_hotkey));
                        st.cfg.auto_start = is_checked(st.ctrl_autostart);
                        st.cfg.show_overlay = is_checked(st.ctrl_overlay);
                        st.cfg.play_chime = is_checked(st.ctrl_chime);
                        st.cfg.restore_clipboard = is_checked(st.ctrl_restore_clip);
                        parent = st.parent_hwnd;
                        if let Ok(mut saved) = SAVED_CONFIG.lock() {
                            *saved = Some(st.cfg.clone());
                        }
                    }
                }
                if !parent.is_null() {
                    PostMessageW(parent, WM_APP_SETTINGS_SAVED, 0, 0);
                }
                DestroyWindow(hwnd);
                return 0;
            }

            if id == IDC_CANCEL {
                DestroyWindow(hwnd);
                return 0;
            }
            0
        }
        WM_CLOSE => {
            DestroyWindow(hwnd);
            0
        }
        WM_DESTROY => {
            if let Ok(mut guard) = SETTINGS_STATE.lock() {
                if let Some(st) = guard.take() {
                    DeleteObject(st.font_normal as _);
                    DeleteObject(st.font_bold as _);
                }
            }
            crate::memory::trim_working_set();
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn create_font(height: i32, weight: i32) -> HFONT {
    unsafe {
        CreateFontW(
            height,
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            OUT_DEFAULT_PRECIS as u32,
            CLIP_DEFAULT_PRECIS as u32,
            CLEARTYPE_QUALITY as u32,
            (DEFAULT_PITCH | FF_SWISS) as u32,
            to_wide("Segoe UI").as_ptr(),
        )
    }
}

fn set_font(hwnd: HWND, font: HFONT) {
    unsafe {
        SendMessageW(hwnd, WM_SETFONT, font as usize, 1);
    }
}

fn create_label(
    parent: HWND,
    hinst: *mut core::ffi::c_void,
    font: HFONT,
    text: &str,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
) -> HWND {
    create_label_id(parent, hinst, font, text, 0, x, y, w, h)
}

fn create_label_id(
    parent: HWND,
    hinst: *mut core::ffi::c_void,
    font: HFONT,
    text: &str,
    id: isize,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
) -> HWND {
    let hwnd = unsafe {
        CreateWindowExW(
            0,
            to_wide("STATIC").as_ptr(),
            to_wide(text).as_ptr(),
            WS_CHILD | WS_VISIBLE,
            x,
            y,
            w,
            h,
            parent,
            id as _,
            hinst,
            std::ptr::null(),
        )
    };
    set_font(hwnd, font);
    hwnd
}

fn create_edit(
    parent: HWND,
    hinst: *mut core::ffi::c_void,
    font: HFONT,
    id: isize,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    password: bool,
) -> HWND {
    let style = WS_CHILD
        | WS_VISIBLE
        | WS_TABSTOP
        | WS_BORDER
        | ES_AUTOHSCROLL as u32
        | if password { ES_PASSWORD as u32 } else { 0 };
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_CLIENTEDGE,
            to_wide("EDIT").as_ptr(),
            to_wide("").as_ptr(),
            style,
            x,
            y,
            w,
            h,
            parent,
            id as _,
            hinst,
            std::ptr::null(),
        )
    };
    set_font(hwnd, font);
    hwnd
}

fn create_combobox(
    parent: HWND,
    hinst: *mut core::ffi::c_void,
    font: HFONT,
    id: isize,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
) -> HWND {
    let hwnd = unsafe {
        CreateWindowExW(
            0,
            to_wide("COMBOBOX").as_ptr(),
            to_wide("").as_ptr(),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_VSCROLL | CBS_DROPDOWNLIST as u32,
            x,
            y,
            w,
            h,
            parent,
            id as _,
            hinst,
            std::ptr::null(),
        )
    };
    set_font(hwnd, font);
    hwnd
}

fn create_checkbox(
    parent: HWND,
    hinst: *mut core::ffi::c_void,
    font: HFONT,
    text: &str,
    id: isize,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    checked: bool,
) -> HWND {
    let hwnd = unsafe {
        CreateWindowExW(
            0,
            to_wide("BUTTON").as_ptr(),
            to_wide(text).as_ptr(),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_AUTOCHECKBOX as u32,
            x,
            y,
            w,
            h,
            parent,
            id as _,
            hinst,
            std::ptr::null(),
        )
    };
    set_font(hwnd, font);
    unsafe {
        SendMessageW(
            hwnd,
            BM_SETCHECK,
            if checked { BST_CHECKED } else { BST_UNCHECKED },
            0,
        );
    }
    hwnd
}

fn create_button(
    parent: HWND,
    hinst: *mut core::ffi::c_void,
    font: HFONT,
    text: &str,
    id: isize,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    is_default: bool,
) -> HWND {
    let style = WS_CHILD
        | WS_VISIBLE
        | WS_TABSTOP
        | if is_default {
            BS_DEFPUSHBUTTON as u32
        } else {
            BS_PUSHBUTTON as u32
        };
    let hwnd = unsafe {
        CreateWindowExW(
            0,
            to_wide("BUTTON").as_ptr(),
            to_wide(text).as_ptr(),
            style,
            x,
            y,
            w,
            h,
            parent,
            id as _,
            hinst,
            std::ptr::null(),
        )
    };
    set_font(hwnd, font);
    hwnd
}

fn combo_add(hwnd: HWND, text: &str) {
    let w = to_wide(text);
    unsafe {
        SendMessageW(hwnd, CB_ADDSTRING, 0, w.as_ptr() as isize);
    }
}

fn combo_select(hwnd: HWND, idx: usize) {
    unsafe {
        SendMessageW(hwnd, CB_SETCURSEL, idx, 0);
    }
}

fn combo_get_sel(hwnd: HWND) -> usize {
    let r = unsafe { SendMessageW(hwnd, CB_GETCURSEL, 0, 0) };
    if r < 0 { 0 } else { r as usize }
}

fn is_checked(hwnd: HWND) -> bool {
    unsafe { SendMessageW(hwnd, BM_GETCHECK, 0, 0) as usize == BST_CHECKED }
}

fn set_window_text(hwnd: HWND, text: &str) {
    unsafe {
        SetWindowTextW(hwnd, to_wide(text).as_ptr());
    }
}

fn get_window_text(hwnd: HWND) -> String {
    unsafe {
        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; (len + 1) as usize];
        let copied = GetWindowTextW(hwnd, buf.as_mut_ptr(), len + 1);
        String::from_utf16_lossy(&buf[..copied as usize])
    }
}
