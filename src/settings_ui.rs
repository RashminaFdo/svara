use crate::config::{AppConfig, HotkeyPreset, Language, OfflineModel, Provider};
use crate::glass;
use crate::offline;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::sync::Mutex;
use windows_sys::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleDC, CreateDIBSection, CreateFontW, CreatePen,
    CreateSolidBrush, DeleteDC, DeleteObject, DrawTextW, EndPaint, FillRect, InvalidateRect,
    RoundRect, SelectObject, SetBkColor, SetBkMode, SetTextColor, BITMAPINFO, BITMAPINFOHEADER,
    BI_RGB, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH,
    DIB_RGB_COLORS, DT_CENTER, DT_LEFT, DT_SINGLELINE, DT_VCENTER, FF_SWISS, FW_BOLD, FW_NORMAL,
    FW_SEMIBOLD, HBRUSH, HDC, HFONT, OUT_DEFAULT_PRECIS, PAINTSTRUCT, PS_SOLID, SRCCOPY,
    TRANSPARENT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::DRAWITEMSTRUCT;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, GetSystemMetrics,
    GetWindowTextLengthW, GetWindowTextW, LoadImageW, PostMessageW, RegisterClassExW,
    SendMessageW, SetForegroundWindow, SetWindowTextW, ShowWindow, BM_GETCHECK, BM_SETCHECK,
    BS_AUTOCHECKBOX, BS_OWNERDRAW, CBS_DROPDOWNLIST, CB_ADDSTRING, CB_GETCURSEL, CB_SETCURSEL,
    CBN_SELCHANGE, CS_HREDRAW, CS_VREDRAW, ES_AUTOHSCROLL, ES_PASSWORD, HICON, IMAGE_ICON,
    LR_DEFAULTSIZE, SM_CXSCREEN, SM_CYSCREEN, SW_HIDE, SW_SHOW, WM_APP, WM_CLOSE, WM_COMMAND,
    WM_CTLCOLORBTN, WM_CTLCOLOREDIT, WM_CTLCOLORLISTBOX, WM_CTLCOLORSTATIC, WM_DESTROY,
    WM_DRAWITEM, WM_ERASEBKGND, WM_PAINT, WM_SETFONT, WNDCLASSEXW, WS_CAPTION, WS_CHILD,
    WS_OVERLAPPED, WS_SYSMENU, WS_TABSTOP, WS_VISIBLE, WS_VSCROLL,
};

pub const WM_APP_SETTINGS_SAVED: u32 = WM_APP + 20;

const IDC_PROVIDER: isize = 201;
const IDC_GUIDE_TEXT: isize = 202;
const IDC_GET_KEY: isize = 203;
const IDC_API_KEY_LABEL: isize = 204;
const IDC_API_KEY: isize = 205;
const IDC_SHOW_KEY: isize = 206;
const IDC_OFFLINE_MODEL: isize = 207;
const IDC_MODEL_LABEL: isize = 208;
const IDC_MODEL: isize = 209;
const IDC_ENDPOINT_LABEL: isize = 210;
const IDC_ENDPOINT: isize = 211;
const IDC_LANGUAGE: isize = 212;
const IDC_HOTKEY: isize = 213;
const IDC_AUTOSTART: isize = 214;
const IDC_OVERLAY: isize = 215;
const IDC_CHIME: isize = 216;
const IDC_RESTORE_CLIP: isize = 217;
const IDC_SAVE: isize = 218;
const IDC_CANCEL: isize = 219;

const EM_SETPASSWORDCHAR: u32 = 0x00CC;
const BST_CHECKED: usize = 1;
const BST_UNCHECKED: usize = 0;
const ODS_SELECTED: u32 = 0x0001;

const WIN_W: i32 = 540;
const WIN_H: i32 = 668;

fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
}

struct SettingsState {
    hwnd: Option<HWND>,
    parent_hwnd: HWND,
    cfg: AppConfig,
    font_normal: HFONT,
    font_bold: HFONT,
    font_small: HFONT,
    font_title: HFONT,
    font_sub: HFONT,
    brush_card: HBRUSH,
    brush_input: HBRUSH,
    ctrl_provider: HWND,
    ctrl_guide: HWND,
    ctrl_get_key: HWND,
    ctrl_api_key_label: HWND,
    ctrl_api_key: HWND,
    ctrl_show_key: HWND,
    ctrl_offline_model: HWND,
    ctrl_model_label: HWND,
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

    let class_name = to_wide("SvaraLiquidGlassSettingsV2Class");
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
        hbrBackground: std::ptr::null_mut(),
        lpszMenuName: std::ptr::null(),
        lpszClassName: class_name.as_ptr(),
        hIconSm: hicon,
    };

    unsafe {
        RegisterClassExW(&wc);
    }

    let screen_w = unsafe { GetSystemMetrics(SM_CXSCREEN) };
    let screen_h = unsafe { GetSystemMetrics(SM_CYSCREEN) };
    let x = (screen_w - WIN_W) / 2;
    let y = ((screen_h - WIN_H) / 2).max(20);

    let hwnd = unsafe {
        CreateWindowExW(
            0,
            class_name.as_ptr(),
            to_wide("Svara — Settings").as_ptr(),
            WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU,
            x,
            y,
            WIN_W,
            WIN_H,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinstance,
            std::ptr::null(),
        )
    };

    if hwnd.is_null() {
        return;
    }

    glass::enable_liquid_glass(hwnd, 0x721C130C, true);

    let font_normal = create_font(-14, FW_NORMAL as i32);
    let font_bold = create_font(-13, FW_SEMIBOLD as i32);
    let font_small = create_font(-12, FW_NORMAL as i32);
    let font_title = create_font(-20, FW_BOLD as i32);
    let font_sub = create_font(-12, FW_NORMAL as i32);
    let brush_card = unsafe { CreateSolidBrush(rgb(20, 27, 45)) };
    let brush_input = unsafe { CreateSolidBrush(rgb(13, 18, 32)) };

    let x_pad = 34;
    let full_w = 454;
    let mut y_cur = 76;

    // --- Card 1: Speech Engine + Per-Model Free Link & Step-by-Step Guide ---
    create_label(hwnd, hinstance, font_bold, "SPEECH ENGINE (100% FREE)", x_pad, y_cur, full_w, 18);
    y_cur += 22;
    let ctrl_provider = create_combobox(hwnd, hinstance, font_normal, IDC_PROVIDER, x_pad, y_cur, full_w, 180);
    for idx in 0..4 {
        combo_add(ctrl_provider, Provider::from_index(idx).display_name());
    }
    combo_select(ctrl_provider, cfg.provider.to_index());
    y_cur += 34;

    // Direct action / Free API key link button for the selected engine
    let ctrl_get_key = create_glass_button(
        hwnd,
        hinstance,
        font_bold,
        "Built-in Free Offline AI — Ready",
        IDC_GET_KEY,
        x_pad,
        y_cur,
        full_w,
        28,
    );
    y_cur += 34;

    // Step-by-step instructions for the selected engine (3 lines)
    let ctrl_guide = create_label_id(
        hwnd,
        hinstance,
        font_small,
        "",
        IDC_GUIDE_TEXT,
        x_pad,
        y_cur,
        full_w,
        48,
    );
    y_cur += 54;

    // Row for either Offline Model Picker (when BuiltInFree) OR API Key (when Cloud)
    let ctrl_api_key_label = create_label_id(
        hwnd,
        hinstance,
        font_bold,
        "API KEY",
        IDC_API_KEY_LABEL,
        x_pad,
        y_cur,
        full_w,
        18,
    );
    y_cur += 20;

    let ctrl_offline_model = create_combobox(
        hwnd,
        hinstance,
        font_normal,
        IDC_OFFLINE_MODEL,
        x_pad,
        y_cur,
        full_w,
        150,
    );
    for idx in 0..3 {
        combo_add(ctrl_offline_model, OfflineModel::from_index(idx).display_name());
    }
    combo_select(ctrl_offline_model, cfg.offline_model.to_index());

    let ctrl_api_key = create_edit(
        hwnd,
        hinstance,
        font_normal,
        IDC_API_KEY,
        x_pad,
        y_cur,
        full_w - 76,
        26,
        true,
    );
    let ctrl_show_key = create_glass_button(
        hwnd,
        hinstance,
        font_normal,
        "Show",
        IDC_SHOW_KEY,
        x_pad + full_w - 68,
        y_cur,
        68,
        26,
    );
    y_cur += 34;

    // Model + Custom Endpoint URL row
    let half_w = (full_w - 14) / 2;
    let ctrl_model_label = create_label_id(
        hwnd,
        hinstance,
        font_bold,
        "CLOUD MODEL",
        IDC_MODEL_LABEL,
        x_pad,
        y_cur,
        half_w,
        18,
    );
    let ctrl_endpoint_label = create_label_id(
        hwnd,
        hinstance,
        font_bold,
        "CUSTOM ENDPOINT URL",
        IDC_ENDPOINT_LABEL,
        x_pad + half_w + 14,
        y_cur,
        half_w,
        18,
    );
    y_cur += 20;
    let ctrl_model = create_edit(hwnd, hinstance, font_normal, IDC_MODEL, x_pad, y_cur, half_w, 26, false);
    let ctrl_endpoint = create_edit(
        hwnd,
        hinstance,
        font_normal,
        IDC_ENDPOINT,
        x_pad + half_w + 14,
        y_cur,
        half_w,
        26,
        false,
    );
    set_window_text(ctrl_endpoint, &cfg.custom_endpoint);
    y_cur += 54;

    // --- Card 2: Language & Push-to-Talk Hotkey ---
    create_label(hwnd, hinstance, font_bold, "DEFAULT LANGUAGE", x_pad, y_cur, half_w, 18);
    create_label(
        hwnd,
        hinstance,
        font_bold,
        "PUSH-TO-TALK HOTKEY",
        x_pad + half_w + 14,
        y_cur,
        half_w,
        18,
    );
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
        x_pad + half_w + 14,
        y_cur,
        half_w,
        200,
    );
    for idx in 0..6 {
        combo_add(ctrl_hotkey, HotkeyPreset::from_index(idx).display_name());
    }
    combo_select(ctrl_hotkey, cfg.hotkey.to_index());
    y_cur += 56;

    // --- Card 3: Preferences ---
    let ctrl_autostart = create_checkbox(
        hwnd,
        hinstance,
        font_normal,
        "Start Svara automatically with Windows",
        IDC_AUTOSTART,
        x_pad,
        y_cur,
        full_w,
        22,
        cfg.auto_start,
    );
    y_cur += 26;
    let ctrl_overlay = create_checkbox(
        hwnd,
        hinstance,
        font_normal,
        "Show Liquid Glass AI voice pill when hotkey is held",
        IDC_OVERLAY,
        x_pad,
        y_cur,
        full_w,
        22,
        cfg.show_overlay,
    );
    y_cur += 26;
    let ctrl_chime = create_checkbox(
        hwnd,
        hinstance,
        font_normal,
        "Play subtle audio chime on start / stop",
        IDC_CHIME,
        x_pad,
        y_cur,
        full_w,
        22,
        cfg.play_chime,
    );
    y_cur += 26;
    let ctrl_restore_clip = create_checkbox(
        hwnd,
        hinstance,
        font_normal,
        "Restore previous clipboard content after pasting",
        IDC_RESTORE_CLIP,
        x_pad,
        y_cur,
        full_w,
        22,
        cfg.restore_clipboard,
    );
    y_cur += 44;

    // Bottom Liquid Glass Pill Buttons
    create_glass_button(
        hwnd,
        hinstance,
        font_bold,
        "Save Settings",
        IDC_SAVE,
        x_pad + full_w - 236,
        y_cur,
        130,
        34,
    );
    create_glass_button(
        hwnd,
        hinstance,
        font_normal,
        "Cancel",
        IDC_CANCEL,
        x_pad + full_w - 96,
        y_cur,
        96,
        34,
    );

    let active_provider = cfg.provider;
    let state = SettingsState {
        hwnd: Some(hwnd),
        parent_hwnd,
        cfg,
        font_normal,
        font_bold,
        font_small,
        font_title,
        font_sub,
        brush_card,
        brush_input,
        ctrl_provider,
        ctrl_guide,
        ctrl_get_key,
        ctrl_api_key_label,
        ctrl_api_key,
        ctrl_show_key,
        ctrl_offline_model,
        ctrl_model_label,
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
    match st.active_provider {
        Provider::BuiltInFree => {
            st.cfg.offline_model = OfflineModel::from_index(combo_get_sel(st.ctrl_offline_model));
        }
        Provider::Groq => {
            st.cfg.groq_api_key = get_window_text(st.ctrl_api_key);
            st.cfg.groq_model = get_window_text(st.ctrl_model);
        }
        Provider::Gemini => {
            st.cfg.gemini_api_key = get_window_text(st.ctrl_api_key);
            st.cfg.gemini_model = get_window_text(st.ctrl_model);
        }
        Provider::CustomOpenAi => {
            st.cfg.custom_api_key = get_window_text(st.ctrl_api_key);
            st.cfg.custom_model = get_window_text(st.ctrl_model);
            st.cfg.custom_endpoint = get_window_text(st.ctrl_endpoint);
        }
    }
}

fn populate_provider_fields(st: &SettingsState, provider: Provider) {
    let is_offline = provider == Provider::BuiltInFree;
    let is_custom = provider == Provider::CustomOpenAi;

    unsafe {
        // Toggle Offline Model dropdown vs Cloud API Key input
        ShowWindow(st.ctrl_offline_model, if is_offline { SW_SHOW } else { SW_HIDE });
        ShowWindow(st.ctrl_api_key, if is_offline { SW_HIDE } else { SW_SHOW });
        ShowWindow(st.ctrl_show_key, if is_offline { SW_HIDE } else { SW_SHOW });

        EnableWindow(st.ctrl_model, if is_offline { 0 } else { 1 });
        EnableWindow(st.ctrl_model_label, if is_offline { 0 } else { 1 });
        EnableWindow(st.ctrl_endpoint, if is_custom { 1 } else { 0 });
        EnableWindow(st.ctrl_endpoint_label, if is_custom { 1 } else { 0 });
    }

    match provider {
        Provider::BuiltInFree => {
            let model = OfflineModel::from_index(combo_get_sel(st.ctrl_offline_model));
            let ready = offline::is_ready(model);
            set_window_text(st.ctrl_api_key_label, "OFFLINE AI MODEL (0 MB IDLE RAM)");
            set_window_text(
                st.ctrl_get_key,
                if ready {
                    "Offline AI Installed & Ready ✓ (Open Folder)"
                } else {
                    "Zero API Keys Needed · Auto-Downloads on First Use (Click to Pre-Download)"
                },
            );
            set_window_text(
                st.ctrl_guide,
                "Install & play — NO API key or account required! On your first dictation, Svara downloads the free open-source Whisper AI once. It runs on-demand at low priority and exits immediately (0 MB idle RAM).",
            );
            set_window_text(st.ctrl_model, "Built-in whisper.cpp (local)");
        }
        Provider::Groq => {
            set_window_text(st.ctrl_api_key_label, "GROQ API KEY (STARTS WITH gsk_)");
            set_window_text(
                st.ctrl_get_key,
                "Get Free Groq API Key  →  console.groq.com/keys ↗",
            );
            set_window_text(
                st.ctrl_guide,
                "How to get your FREE Groq key (no credit card):\n1. Click the link button above & sign in with Google/GitHub.\n2. Click 'Create API Key', copy it, paste below & click Save.",
            );
            set_window_text(st.ctrl_api_key, &st.cfg.groq_api_key);
            set_window_text(st.ctrl_model, &st.cfg.groq_model);
        }
        Provider::Gemini => {
            set_window_text(st.ctrl_api_key_label, "GEMINI API KEY (STARTS WITH AIza)");
            set_window_text(
                st.ctrl_get_key,
                "Get Free Gemini API Key  →  aistudio.google.com/apikey ↗",
            );
            set_window_text(
                st.ctrl_guide,
                "How to get your FREE Gemini key (best Sinhala + Singlish):\n1. Click the link button above & sign in with Google.\n2. Click 'Create API key', copy it, paste below & click Save.",
            );
            set_window_text(st.ctrl_api_key, &st.cfg.gemini_api_key);
            set_window_text(st.ctrl_model, &st.cfg.gemini_model);
        }
        Provider::CustomOpenAi => {
            set_window_text(st.ctrl_api_key_label, "API KEY (OPTIONAL FOR LOCAL SERVERS)");
            set_window_text(
                st.ctrl_get_key,
                "Open Whisper.cpp Server Guide  →  github.com/ggml-org/whisper.cpp ↗",
            );
            set_window_text(
                st.ctrl_guide,
                "Point Svara to any local or custom OpenAI-compatible /v1/audio/transcriptions server. Enter the URL & model below and click Save.",
            );
            set_window_text(st.ctrl_api_key, &st.cfg.custom_api_key);
            set_window_text(st.ctrl_model, &st.cfg.custom_model);
        }
    }

    set_window_text(st.ctrl_endpoint, &st.cfg.custom_endpoint);
    unsafe {
        InvalidateRect(st.ctrl_get_key, std::ptr::null(), 1);
        InvalidateRect(st.ctrl_guide, std::ptr::null(), 1);
        InvalidateRect(st.ctrl_api_key_label, std::ptr::null(), 1);
    }
}

unsafe extern "system" fn settings_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            paint_liquid_glass_background(hwnd, hdc);
            EndPaint(hwnd, &ps);
            0
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
            let hdc = wparam as HDC;
            let ctrl = lparam as HWND;
            let is_guide = if let Ok(g) = SETTINGS_STATE.lock() {
                g.as_ref().map(|s| s.ctrl_guide == ctrl).unwrap_or(false)
            } else {
                false
            };
            SetTextColor(
                hdc,
                if is_guide {
                    rgb(148, 197, 235) // soft ice-cyan guide text
                } else {
                    rgb(226, 232, 240)
                },
            );
            SetBkMode(hdc, TRANSPARENT as i32);
            if let Ok(guard) = SETTINGS_STATE.lock() {
                if let Some(st) = guard.as_ref() {
                    SetBkColor(hdc, rgb(20, 27, 45));
                    return st.brush_card as LRESULT;
                }
            }
            0
        }
        WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => {
            let hdc = wparam as HDC;
            SetTextColor(hdc, rgb(248, 250, 252));
            SetBkColor(hdc, rgb(13, 18, 32));
            if let Ok(guard) = SETTINGS_STATE.lock() {
                if let Some(st) = guard.as_ref() {
                    return st.brush_input as LRESULT;
                }
            }
            0
        }
        WM_DRAWITEM => {
            let dis = &*(lparam as *const DRAWITEMSTRUCT);
            draw_liquid_glass_button(dis);
            1
        }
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

            if id == IDC_OFFLINE_MODEL && notif == CBN_SELCHANGE {
                if let Ok(mut guard) = SETTINGS_STATE.lock() {
                    if let Some(st) = guard.as_mut() {
                        st.cfg.offline_model =
                            OfflineModel::from_index(combo_get_sel(st.ctrl_offline_model));
                        populate_provider_fields(st, Provider::BuiltInFree);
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
                        InvalidateRect(st.ctrl_api_key, std::ptr::null(), 1);
                        InvalidateRect(st.ctrl_show_key, std::ptr::null(), 1);
                    }
                }
                return 0;
            }

            if id == IDC_GET_KEY {
                let (prov, model, btn_hwnd) = if let Ok(guard) = SETTINGS_STATE.lock() {
                    if let Some(st) = guard.as_ref() {
                        (
                            st.active_provider,
                            OfflineModel::from_index(combo_get_sel(st.ctrl_offline_model)),
                            st.ctrl_get_key,
                        )
                    } else {
                        (Provider::BuiltInFree, OfflineModel::SmallQ5, std::ptr::null_mut())
                    }
                } else {
                    (Provider::BuiltInFree, OfflineModel::SmallQ5, std::ptr::null_mut())
                };

                if prov == Provider::BuiltInFree {
                    if offline::is_ready(model) {
                        let dir = offline::offline_dir();
                        ShellExecuteW(
                            std::ptr::null_mut(),
                            to_wide("open").as_ptr(),
                            to_wide(&dir.to_string_lossy()).as_ptr(),
                            std::ptr::null(),
                            std::ptr::null(),
                            SW_SHOW,
                        );
                    } else {
                        // Trigger background pre-download with live button progress
                        set_window_text(btn_hwnd, "Downloading Offline AI... 0%");
                        InvalidateRect(btn_hwnd, std::ptr::null(), 1);
                        let btn_raw = btn_hwnd as isize;
                        std::thread::spawn(move || {
                            let res = offline::ensure_installed(model, |status| {
                                let label = format!("Downloading Offline AI... ({status})");
                                set_window_text(btn_raw as HWND, &label);
                                InvalidateRect(btn_raw as HWND, std::ptr::null(), 1);
                            });
                            let done_label = match res {
                                Ok(()) => "Offline AI Installed & Ready ✓ (Open Folder)".to_string(),
                                Err(e) => format!("Download error: {e}"),
                            };
                            set_window_text(btn_raw as HWND, &done_label);
                            InvalidateRect(btn_raw as HWND, std::ptr::null(), 1);
                        });
                    }
                    return 0;
                }

                let url = match prov {
                    Provider::Groq => "https://console.groq.com/keys",
                    Provider::Gemini => "https://aistudio.google.com/apikey",
                    Provider::CustomOpenAi => "https://github.com/ggml-org/whisper.cpp",
                    Provider::BuiltInFree => "",
                };
                if !url.is_empty() {
                    ShellExecuteW(
                        std::ptr::null_mut(),
                        to_wide("open").as_ptr(),
                        to_wide(url).as_ptr(),
                        std::ptr::null(),
                        std::ptr::null(),
                        SW_SHOW,
                    );
                }
                return 0;
            }

            if id == IDC_SAVE {
                let mut parent = std::ptr::null_mut();
                if let Ok(mut guard) = SETTINGS_STATE.lock() {
                    if let Some(st) = guard.as_mut() {
                        stash_provider_fields(st);
                        st.cfg.provider = st.active_provider;
                        st.cfg.offline_model =
                            OfflineModel::from_index(combo_get_sel(st.ctrl_offline_model));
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
                    DeleteObject(st.font_small as _);
                    DeleteObject(st.font_title as _);
                    DeleteObject(st.font_sub as _);
                    DeleteObject(st.brush_card as _);
                    DeleteObject(st.brush_input as _);
                }
            }
            crate::memory::trim_working_set();
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe fn paint_liquid_glass_background(hwnd: HWND, hdc: HDC) {
    let mut rc: RECT = std::mem::zeroed();
    GetClientRect(hwnd, &mut rc);
    let w = (rc.right - rc.left).max(1);
    let h = (rc.bottom - rc.top).max(1);

    let mem_dc = CreateCompatibleDC(hdc);
    let mut bmi: BITMAPINFO = std::mem::zeroed();
    bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    bmi.bmiHeader.biWidth = w;
    bmi.bmiHeader.biHeight = -h;
    bmi.bmiHeader.biPlanes = 1;
    bmi.bmiHeader.biBitCount = 32;
    bmi.bmiHeader.biCompression = BI_RGB;

    let mut bits_ptr: *mut core::ffi::c_void = std::ptr::null_mut();
    let hbm = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits_ptr, std::ptr::null_mut(), 0);
    if hbm.is_null() || bits_ptr.is_null() {
        DeleteDC(mem_dc);
        return;
    }

    let old_bm = SelectObject(mem_dc, hbm as _);
    let pixels = std::slice::from_raw_parts_mut(bits_ptr as *mut u32, (w * h) as usize);

    let cards: [(f32, f32, f32, f32); 3] = [
        (20.0, 64.0, (w - 20) as f32, 336.0),  // Speech Engine, Free Link, Guide & Model
        (20.0, 348.0, (w - 20) as f32, 430.0), // Language & Hotkey
        (20.0, 442.0, (w - 20) as f32, 568.0), // Preferences
    ];

    for y in 0..h {
        let fy = y as f32;
        let row = (y * w) as usize;
        for x in 0..w {
            let fx = x as f32;

            let mut r = 0.05f32;
            let mut g = 0.07f32;
            let mut b = 0.12f32;
            let mut a = 0.42f32;

            let d1 = ((fx - 46.0).powi(2) + (fy - 26.0).powi(2)).sqrt();
            if d1 < 180.0 {
                let f = (1.0 - d1 / 180.0).powf(2.2) * 0.24;
                r += 0.14 * f;
                g += 0.82 * f;
                b += 0.96 * f;
                a = (a + f * 0.4).min(0.95);
            }
            let d2 = ((fx - (w as f32 - 60.0)).powi(2) + (fy - 34.0).powi(2)).sqrt();
            if d2 < 200.0 {
                let f = (1.0 - d2 / 200.0).powf(2.2) * 0.20;
                r += 0.56 * f;
                g += 0.34 * f;
                b += 0.96 * f;
                a = (a + f * 0.35).min(0.95);
            }

            for &(x0, y0, x1, y1) in &cards {
                let cx = (x0 + x1) * 0.5;
                let cy = (y0 + y1) * 0.5;
                let hx = (x1 - x0) * 0.5;
                let hy = (y1 - y0) * 0.5;
                let rad = 14.0;
                let qx = (fx - cx).abs() - hx + rad;
                let qy = (fy - cy).abs() - hy + rad;
                let d = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - rad;

                if d < 1.2 {
                    let inside = (1.0 - d).clamp(0.0, 1.0);
                    r = r * (1.0 - inside * 0.85) + (20.0 / 255.0) * (inside * 0.85);
                    g = g * (1.0 - inside * 0.85) + (27.0 / 255.0) * (inside * 0.85);
                    b = b * (1.0 - inside * 0.85) + (45.0 / 255.0) * (inside * 0.85);
                    a = (a + inside * 0.44).min(0.88);

                    let top_f = (1.0 - ((fy - y0) / 28.0).clamp(0.0, 1.0)).powf(2.0);
                    let sheen = top_f * 0.09 * inside;
                    r += sheen;
                    g += sheen * 1.05;
                    b += sheen * 1.12;

                    let rim = (1.0 - (d + 0.6).abs() / 1.1).clamp(0.0, 1.0);
                    if rim > 0.0 {
                        let rim_a = rim * (0.20 + top_f * 0.25);
                        r += 0.85 * rim_a;
                        g += 0.92 * rim_a;
                        b += 1.0 * rim_a;
                        a = (a + rim_a).min(0.98);
                    }
                }
            }

            let pa = a.clamp(0.0, 1.0);
            let pr = (r.clamp(0.0, 1.0) * pa * 255.0) as u32;
            let pg = (g.clamp(0.0, 1.0) * pa * 255.0) as u32;
            let pb = (b.clamp(0.0, 1.0) * pa * 255.0) as u32;
            let pi = (pa * 255.0) as u32;
            pixels[row + x as usize] = (pi << 24) | (pr << 16) | (pg << 8) | pb;
        }
    }

    let (font_title, font_sub) = if let Ok(g) = SETTINGS_STATE.lock() {
        g.as_ref()
            .map(|s| (s.font_title, s.font_sub))
            .unwrap_or((std::ptr::null_mut(), std::ptr::null_mut()))
    } else {
        (std::ptr::null_mut(), std::ptr::null_mut())
    };

    if !font_title.is_null() {
        draw_header_text_argb(
            hdc,
            pixels,
            w,
            h,
            "Svara (ස්වර)",
            font_title,
            RECT { left: 26, top: 12, right: w - 24, bottom: 38 },
            (0.97, 0.98, 1.0),
        );
        draw_header_text_argb(
            hdc,
            pixels,
            w,
            h,
            "Free Install-and-Play Voice-to-Text · Sinhala & English · Liquid Glass",
            font_sub,
            RECT { left: 26, top: 37, right: w - 24, bottom: 56 },
            (0.58, 0.72, 0.86),
        );
    }

    BitBlt(hdc, 0, 0, w, h, mem_dc, 0, 0, SRCCOPY);

    SelectObject(mem_dc, old_bm);
    DeleteObject(hbm as _);
    DeleteDC(mem_dc);
}

unsafe fn draw_header_text_argb(
    hdc: HDC,
    dst: &mut [u32],
    w: i32,
    h: i32,
    text: &str,
    font: HFONT,
    mut rect: RECT,
    color: (f32, f32, f32),
) {
    let text_dc = CreateCompatibleDC(hdc);
    let mut bmi: BITMAPINFO = std::mem::zeroed();
    bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    bmi.bmiHeader.biWidth = w;
    bmi.bmiHeader.biHeight = -h;
    bmi.bmiHeader.biPlanes = 1;
    bmi.bmiHeader.biBitCount = 32;
    bmi.bmiHeader.biCompression = BI_RGB;

    let mut bits_ptr: *mut core::ffi::c_void = std::ptr::null_mut();
    let hbm = CreateDIBSection(text_dc, &bmi, DIB_RGB_COLORS, &mut bits_ptr, std::ptr::null_mut(), 0);
    if hbm.is_null() || bits_ptr.is_null() {
        DeleteDC(text_dc);
        return;
    }

    let old_bm = SelectObject(text_dc, hbm as _);
    let src = std::slice::from_raw_parts_mut(bits_ptr as *mut u32, (w * h) as usize);
    src.fill(0);

    let old_font = SelectObject(text_dc, font as _);
    SetBkMode(text_dc, TRANSPARENT as i32);
    SetTextColor(text_dc, 0x00FFFFFF);

    let wide = to_wide(text);
    DrawTextW(
        text_dc,
        wide.as_ptr(),
        (wide.len() - 1) as i32,
        &mut rect,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
    );

    for y in rect.top.max(0)..rect.bottom.min(h) {
        let row = (y * w) as usize;
        for x in rect.left.max(0)..rect.right.min(w) {
            let p = src[row + x as usize];
            if p != 0 {
                let r = ((p >> 16) & 0xFF) as f32 / 255.0;
                let g = ((p >> 8) & 0xFF) as f32 / 255.0;
                let b = (p & 0xFF) as f32 / 255.0;
                let cov = r.max(g).max(b);
                let dst_px = dst[row + x as usize];
                let da = ((dst_px >> 24) & 0xFF) as f32 / 255.0;
                let dr = ((dst_px >> 16) & 0xFF) as f32 / 255.0;
                let dg = ((dst_px >> 8) & 0xFF) as f32 / 255.0;
                let db = (dst_px & 0xFF) as f32 / 255.0;
                let oa = cov + da * (1.0 - cov);
                let or = (color.0 * cov + dr * (1.0 - cov)).clamp(0.0, 1.0);
                let og = (color.1 * cov + dg * (1.0 - cov)).clamp(0.0, 1.0);
                let ob = (color.2 * cov + db * (1.0 - cov)).clamp(0.0, 1.0);
                dst[row + x as usize] = (((oa * 255.0) as u32) << 24)
                    | (((or * 255.0) as u32) << 16)
                    | (((og * 255.0) as u32) << 8)
                    | ((ob * 255.0) as u32);
            }
        }
    }

    SelectObject(text_dc, old_font);
    SelectObject(text_dc, old_bm);
    DeleteObject(hbm as _);
    DeleteDC(text_dc);
}

unsafe fn draw_liquid_glass_button(dis: &DRAWITEMSTRUCT) {
    let hdc = dis.hDC;
    let rc = dis.rcItem;
    let id = dis.CtlID as isize;
    let pressed = (dis.itemState & ODS_SELECTED) != 0;

    let bg_fill = CreateSolidBrush(rgb(20, 27, 45));
    FillRect(hdc, &rc, bg_fill);
    DeleteObject(bg_fill as _);

    let (fill_col, border_col, text_col) = if id == IDC_SAVE {
        if pressed {
            (rgb(8, 145, 178), rgb(103, 232, 249), rgb(255, 255, 255))
        } else {
            (rgb(14, 165, 233), rgb(125, 211, 252), rgb(255, 255, 255))
        }
    } else if id == IDC_GET_KEY {
        if pressed {
            (rgb(67, 56, 202), rgb(167, 139, 250), rgb(245, 243, 255))
        } else {
            (rgb(49, 46, 129), rgb(139, 92, 246), rgb(224, 231, 255))
        }
    } else if pressed {
        (rgb(30, 41, 59), rgb(100, 116, 139), rgb(248, 250, 252))
    } else {
        (rgb(30, 41, 66), rgb(71, 85, 105), rgb(226, 232, 240))
    };

    let brush = CreateSolidBrush(fill_col);
    let pen = CreatePen(PS_SOLID as i32, 1, border_col);
    let old_brush = SelectObject(hdc, brush as _);
    let old_pen = SelectObject(hdc, pen as _);

    let radius = (rc.bottom - rc.top).min(18);
    RoundRect(hdc, rc.left, rc.top, rc.right, rc.bottom, radius, radius);

    let label = get_window_text(dis.hwndItem);
    let wide = to_wide(&label);
    SetBkMode(hdc, TRANSPARENT as i32);
    SetTextColor(hdc, text_col);
    let mut text_rc = rc;
    DrawTextW(
        hdc,
        wide.as_ptr(),
        (wide.len() - 1) as i32,
        &mut text_rc,
        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
    );

    SelectObject(hdc, old_pen);
    SelectObject(hdc, old_brush);
    DeleteObject(pen as _);
    DeleteObject(brush as _);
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
        | ES_AUTOHSCROLL as u32
        | if password { ES_PASSWORD as u32 } else { 0 };
    let hwnd = unsafe {
        CreateWindowExW(
            0,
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
    glass::apply_dark_control_theme(hwnd);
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
    glass::apply_dark_control_theme(hwnd);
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
    glass::apply_dark_control_theme(hwnd);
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

fn create_glass_button(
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
            to_wide("BUTTON").as_ptr(),
            to_wide(text).as_ptr(),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_OWNERDRAW as u32,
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
