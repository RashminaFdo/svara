use crate::config::{AppConfig, HotkeyPreset, Language, Provider};
use crate::glass;
use std::cell::RefCell;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::sync::Mutex;
use windows_sys::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleDC, CreateDIBSection, CreateFontW, CreateSolidBrush,
    DeleteDC, DeleteObject, DrawTextW, EndPaint, InvalidateRect, SelectObject, SetBkColor,
    SetBkMode, SetTextColor, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CLEARTYPE_QUALITY,
    CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH, DIB_RGB_COLORS, DT_CENTER, DT_LEFT,
    DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, FF_SWISS, FW_BOLD, FW_NORMAL, FW_SEMIBOLD, HBRUSH,
    HDC, HFONT, OUT_DEFAULT_PRECIS, PAINTSTRUCT, SRCCOPY, TRANSPARENT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRectEx, CreateWindowExW, DefWindowProcW, DestroyWindow, GetSystemMetrics,
    GetWindowTextLengthW, GetWindowTextW, LoadCursorW, LoadImageW, PostMessageW, RegisterClassExW,
    SendMessageW, SetCursor, SetForegroundWindow, SetWindowTextW, ShowWindow, CS_HREDRAW,
    CS_VREDRAW, ES_AUTOHSCROLL, ES_PASSWORD, HICON, IDC_ARROW, IDC_HAND, IMAGE_ICON,
    LR_DEFAULTSIZE, SM_CXSCREEN, SM_CYSCREEN, SW_SHOW, WM_APP, WM_CLOSE, WM_CTLCOLOREDIT,
    WM_DESTROY, WM_ERASEBKGND, WM_LBUTTONDOWN, WM_MOUSEMOVE, WM_PAINT, WM_SETCURSOR, WM_SETFONT,
    WNDCLASSEXW, WS_CAPTION, WS_CHILD, WS_OVERLAPPED, WS_SYSMENU, WS_TABSTOP, WS_VISIBLE,
};

pub const WM_APP_SETTINGS_SAVED: u32 = WM_APP + 20;

const CLIENT_W: i32 = 540;
const CLIENT_H: i32 = 620;

const IDC_API_KEY: isize = 301;
const IDC_MODEL_OR_URL: isize = 302;
const EM_SETPASSWORDCHAR: u32 = 0x00CC;

#[derive(Clone, Copy, PartialEq, Eq)]
enum HitTarget {
    None,
    Provider(usize),
    GetFreeKey,
    ShowHideKey,
    Language(usize),
    Hotkey(usize),
    ToggleAutostart,
    ToggleOverlay,
    ToggleChime,
    ToggleClipboard,
    Save,
    Cancel,
}

#[derive(Clone, Copy)]
struct RectF {
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
}

impl RectF {
    const fn new(x0: f32, y0: f32, x1: f32, y1: f32) -> Self {
        Self { x0, y0, x1, y1 }
    }
    fn contains(self, x: f32, y: f32) -> bool {
        x >= self.x0 && x <= self.x1 && y >= self.y0 && y <= self.y1
    }
    fn to_rect(self) -> RECT {
        RECT {
            left: self.x0 as i32,
            top: self.y0 as i32,
            right: self.x1 as i32,
            bottom: self.y1 as i32,
        }
    }
}

// Strict 8px-grid Apple HIG layout rectangles
const CARD_ENGINE: RectF = RectF::new(24.0, 74.0, 516.0, 294.0);
const CARD_VOICE: RectF = RectF::new(24.0, 306.0, 516.0, 444.0);
const CARD_PREFS: RectF = RectF::new(24.0, 456.0, 516.0, 556.0);

const BTN_GET_KEY: RectF = RectF::new(364.0, 148.0, 500.0, 174.0);
const INPUT_KEY_SHELL: RectF = RectF::new(40.0, 180.0, 432.0, 210.0);
const BTN_SHOW_KEY: RectF = RectF::new(440.0, 180.0, 500.0, 210.0);
const INPUT_MODEL_SHELL: RectF = RectF::new(132.0, 222.0, 500.0, 250.0);

const BTN_CANCEL: RectF = RectF::new(314.0, 570.0, 400.0, 604.0);
const BTN_SAVE: RectF = RectF::new(410.0, 570.0, 516.0, 604.0);

fn provider_seg_rect(idx: usize) -> RectF {
    let total_w = 460.0;
    let seg_w = total_w / 4.0;
    let x0 = 40.0 + idx as f32 * seg_w;
    RectF::new(x0, 108.0, x0 + seg_w, 138.0)
}

fn lang_seg_rect(idx: usize) -> RectF {
    let total_w = 460.0;
    let seg_w = total_w / 3.0;
    let x0 = 40.0 + idx as f32 * seg_w;
    RectF::new(x0, 338.0, x0 + seg_w, 368.0)
}

fn hotkey_chip_rect(idx: usize) -> RectF {
    let gap = 6.0;
    let chip_w = (460.0 - gap * 5.0) / 6.0;
    let x0 = 40.0 + idx as f32 * (chip_w + gap);
    RectF::new(x0, 400.0, x0 + chip_w, 430.0)
}

fn toggle_row_rect(idx: usize) -> RectF {
    match idx {
        0 => RectF::new(40.0, 468.0, 258.0, 502.0),  // Start with Windows
        1 => RectF::new(282.0, 468.0, 500.0, 502.0), // Floating Liquid Glass pill
        2 => RectF::new(40.0, 510.0, 258.0, 544.0),  // Subtle audio chime
        _ => RectF::new(282.0, 510.0, 500.0, 544.0), // Restore clipboard
    }
}

fn hit_test(x: f32, y: f32) -> HitTarget {
    for i in 0..4 {
        if provider_seg_rect(i).contains(x, y) {
            return HitTarget::Provider(i);
        }
    }
    if BTN_GET_KEY.contains(x, y) {
        return HitTarget::GetFreeKey;
    }
    if BTN_SHOW_KEY.contains(x, y) {
        return HitTarget::ShowHideKey;
    }
    for i in 0..3 {
        if lang_seg_rect(i).contains(x, y) {
            return HitTarget::Language(i);
        }
    }
    for i in 0..6 {
        if hotkey_chip_rect(i).contains(x, y) {
            return HitTarget::Hotkey(i);
        }
    }
    if toggle_row_rect(0).contains(x, y) {
        return HitTarget::ToggleAutostart;
    }
    if toggle_row_rect(1).contains(x, y) {
        return HitTarget::ToggleOverlay;
    }
    if toggle_row_rect(2).contains(x, y) {
        return HitTarget::ToggleChime;
    }
    if toggle_row_rect(3).contains(x, y) {
        return HitTarget::ToggleClipboard;
    }
    if BTN_SAVE.contains(x, y) {
        return HitTarget::Save;
    }
    if BTN_CANCEL.contains(x, y) {
        return HitTarget::Cancel;
    }
    HitTarget::None
}

struct SettingsState {
    hwnd: HWND,
    parent_hwnd: HWND,
    cfg: AppConfig,
    show_key: bool,
    hover: HitTarget,
    ctrl_api_key: HWND,
    ctrl_model: HWND,
    font_title: HFONT,
    font_section: HFONT,
    font_body: HFONT,
    font_small: HFONT,
    font_bold: HFONT,
    brush_input: HBRUSH,
}

// Single-threaded UI state -> ZERO Mutex deadlocks EVER!
thread_local! {
    static SETTINGS: RefCell<Option<SettingsState>> = const { RefCell::new(None) };
}

static SAVED_CONFIG: Mutex<Option<AppConfig>> = Mutex::new(None);

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
}

pub fn take_saved_config() -> Option<AppConfig> {
    SAVED_CONFIG.lock().ok().and_then(|mut g| g.take())
}

pub fn open_settings(parent_hwnd: HWND, cfg: AppConfig) {
    let existing = SETTINGS.with(|cell| cell.borrow().as_ref().map(|s| s.hwnd));
    if let Some(hwnd) = existing {
        unsafe {
            ShowWindow(hwnd, SW_SHOW);
            SetForegroundWindow(hwnd);
        }
        return;
    }

    let class_name = to_wide("SvaraAppleLiquidGlassSettings");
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
        hCursor: unsafe { LoadCursorW(std::ptr::null_mut(), IDC_ARROW) },
        hbrBackground: std::ptr::null_mut(),
        lpszMenuName: std::ptr::null(),
        lpszClassName: class_name.as_ptr(),
        hIconSm: hicon,
    };
    unsafe {
        RegisterClassExW(&wc);
    }

    let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU;
    let mut wr = RECT {
        left: 0,
        top: 0,
        right: CLIENT_W,
        bottom: CLIENT_H,
    };
    unsafe {
        AdjustWindowRectEx(&mut wr, style, 0, 0);
    }
    let win_w = wr.right - wr.left;
    let win_h = wr.bottom - wr.top;
    let screen_w = unsafe { GetSystemMetrics(SM_CXSCREEN) };
    let screen_h = unsafe { GetSystemMetrics(SM_CYSCREEN) };
    let x = (screen_w - win_w) / 2;
    let y = ((screen_h - win_h) / 2).max(20);

    let hwnd = unsafe {
        CreateWindowExW(
            0,
            class_name.as_ptr(),
            to_wide("Svara — Settings").as_ptr(),
            style,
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

    // Real-time background-reactive macOS Liquid Glass Acrylic backdrop
    glass::enable_liquid_glass(hwnd, 0x6216100B, true);

    let font_title = create_font(-20, FW_BOLD as i32);
    let font_section = create_font(-11, FW_SEMIBOLD as i32);
    let font_body = create_font(-13, FW_NORMAL as i32);
    let font_small = create_font(-12, FW_NORMAL as i32);
    let font_bold = create_font(-13, FW_SEMIBOLD as i32);
    let brush_input = unsafe { CreateSolidBrush(rgb(15, 22, 38)) };

    // Only 2 minimal native EDIT boxes (inset cleanly inside our Liquid Glass input shells)
    let ctrl_api_key = create_edit(
        hwnd,
        hinstance,
        font_body,
        IDC_API_KEY,
        (INPUT_KEY_SHELL.x0 + 10.0) as i32,
        (INPUT_KEY_SHELL.y0 + 6.0) as i32,
        (INPUT_KEY_SHELL.x1 - INPUT_KEY_SHELL.x0 - 20.0) as i32,
        18,
        true,
    );
    let ctrl_model = create_edit(
        hwnd,
        hinstance,
        font_body,
        IDC_MODEL_OR_URL,
        (INPUT_MODEL_SHELL.x0 + 10.0) as i32,
        (INPUT_MODEL_SHELL.y0 + 5.0) as i32,
        (INPUT_MODEL_SHELL.x1 - INPUT_MODEL_SHELL.x0 - 20.0) as i32,
        18,
        false,
    );

    let (init_key, init_model) = active_key_and_model(&cfg);

    SETTINGS.with(|cell| {
        *cell.borrow_mut() = Some(SettingsState {
            hwnd,
            parent_hwnd,
            cfg,
            show_key: false,
            hover: HitTarget::None,
            ctrl_api_key,
            ctrl_model,
            font_title,
            font_section,
            font_body,
            font_small,
            font_bold,
            brush_input,
        });
    });

    // Populate edit controls AFTER dropping RefCell borrow
    set_window_text(ctrl_api_key, &init_key);
    set_window_text(ctrl_model, &init_model);

    unsafe {
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
    }
}

fn active_key_and_model(cfg: &AppConfig) -> (String, String) {
    match cfg.provider {
        Provider::Groq => (cfg.groq_api_key.clone(), cfg.groq_model.clone()),
        Provider::Gemini => (cfg.gemini_api_key.clone(), cfg.gemini_model.clone()),
        Provider::Deepgram => (cfg.deepgram_api_key.clone(), cfg.deepgram_model.clone()),
        Provider::CustomOpenAi => (cfg.custom_api_key.clone(), cfg.custom_endpoint.clone()),
    }
}

fn stash_current_inputs() {
    let ctrls = SETTINGS.with(|c| {
        c.borrow()
            .as_ref()
            .map(|s| (s.ctrl_api_key, s.ctrl_model))
    });
    let Some((k_hwnd, m_hwnd)) = ctrls else { return };
    let key_val = get_window_text(k_hwnd);
    let mod_val = get_window_text(m_hwnd);

    SETTINGS.with(|c| {
        if let Some(st) = c.borrow_mut().as_mut() {
            match st.cfg.provider {
                Provider::Groq => {
                    st.cfg.groq_api_key = key_val;
                    st.cfg.groq_model = mod_val;
                }
                Provider::Gemini => {
                    st.cfg.gemini_api_key = key_val;
                    st.cfg.gemini_model = mod_val;
                }
                Provider::Deepgram => {
                    st.cfg.deepgram_api_key = key_val;
                    st.cfg.deepgram_model = mod_val;
                }
                Provider::CustomOpenAi => {
                    st.cfg.custom_api_key = key_val;
                    st.cfg.custom_endpoint = mod_val;
                }
            }
        }
    });
}

unsafe extern "system" fn settings_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => 1,
        WM_CTLCOLOREDIT => {
            let hdc = wparam as HDC;
            SetTextColor(hdc, rgb(248, 250, 252));
            SetBkColor(hdc, rgb(15, 22, 38));
            let brush = SETTINGS.with(|c| c.borrow().as_ref().map(|s| s.brush_input));
            return brush.unwrap_or(std::ptr::null_mut()) as LRESULT;
        }
        WM_SETCURSOR => {
            let is_interactive = SETTINGS.with(|c| {
                c.borrow()
                    .as_ref()
                    .map(|s| s.hover != HitTarget::None)
                    .unwrap_or(false)
            });
            if is_interactive && (lparam & 0xFFFF) == 1 {
                SetCursor(LoadCursorW(std::ptr::null_mut(), IDC_HAND));
                return 1;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_MOUSEMOVE => {
            let x = (lparam & 0xFFFF) as i16 as f32;
            let y = ((lparam >> 16) & 0xFFFF) as i16 as f32;
            let hit = hit_test(x, y);
            let changed = SETTINGS.with(|c| {
                if let Some(st) = c.borrow_mut().as_mut() {
                    if st.hover != hit {
                        st.hover = hit;
                        return true;
                    }
                }
                false
            });
            if changed {
                InvalidateRect(hwnd, std::ptr::null(), 0);
            }
            0
        }
        WM_LBUTTONDOWN => {
            let x = (lparam & 0xFFFF) as i16 as f32;
            let y = ((lparam >> 16) & 0xFFFF) as i16 as f32;
            handle_click(hwnd, hit_test(x, y));
            0
        }
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            paint_settings(hdc);
            EndPaint(hwnd, &ps);
            0
        }
        WM_CLOSE => {
            DestroyWindow(hwnd);
            0
        }
        WM_DESTROY => {
            let resources = SETTINGS.with(|c| c.borrow_mut().take());
            if let Some(st) = resources {
                DeleteObject(st.font_title as _);
                DeleteObject(st.font_section as _);
                DeleteObject(st.font_body as _);
                DeleteObject(st.font_small as _);
                DeleteObject(st.font_bold as _);
                DeleteObject(st.brush_input as _);
            }
            crate::memory::trim_working_set();
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn handle_click(hwnd: HWND, hit: HitTarget) {
    match hit {
        HitTarget::None => {}
        HitTarget::Provider(idx) => {
            stash_current_inputs();
            let next = SETTINGS.with(|c| {
                if let Some(st) = c.borrow_mut().as_mut() {
                    st.cfg.provider = Provider::from_index(idx);
                    let (k, m) = active_key_and_model(&st.cfg);
                    return Some((st.ctrl_api_key, st.ctrl_model, k, m));
                }
                None
            });
            if let Some((k_hwnd, m_hwnd, k, m)) = next {
                set_window_text(k_hwnd, &k);
                set_window_text(m_hwnd, &m);
            }
            unsafe {
                InvalidateRect(hwnd, std::ptr::null(), 0);
            }
        }
        HitTarget::GetFreeKey => {
            let prov = SETTINGS.with(|c| c.borrow().as_ref().map(|s| s.cfg.provider));
            let url = match prov.unwrap_or(Provider::Gemini) {
                Provider::Groq => "https://console.groq.com/keys",
                Provider::Gemini => "https://aistudio.google.com/apikey",
                Provider::Deepgram => "https://console.deepgram.com/",
                Provider::CustomOpenAi => "https://platform.openai.com/api-keys",
            };
            unsafe {
                ShellExecuteW(
                    std::ptr::null_mut(),
                    to_wide("open").as_ptr(),
                    to_wide(url).as_ptr(),
                    std::ptr::null(),
                    std::ptr::null(),
                    SW_SHOW,
                );
            }
        }
        HitTarget::ShowHideKey => {
            let info = SETTINGS.with(|c| {
                if let Some(st) = c.borrow_mut().as_mut() {
                    st.show_key = !st.show_key;
                    return Some((st.ctrl_api_key, st.show_key));
                }
                None
            });
            if let Some((k_hwnd, show)) = info {
                unsafe {
                    SendMessageW(
                        k_hwnd,
                        EM_SETPASSWORDCHAR,
                        if show { 0 } else { '•' as usize },
                        0,
                    );
                    InvalidateRect(k_hwnd, std::ptr::null(), 1);
                    InvalidateRect(hwnd, std::ptr::null(), 0);
                }
            }
        }
        HitTarget::Language(idx) => {
            SETTINGS.with(|c| {
                if let Some(st) = c.borrow_mut().as_mut() {
                    st.cfg.language = Language::from_index(idx);
                }
            });
            unsafe {
                InvalidateRect(hwnd, std::ptr::null(), 0);
            }
        }
        HitTarget::Hotkey(idx) => {
            SETTINGS.with(|c| {
                if let Some(st) = c.borrow_mut().as_mut() {
                    st.cfg.hotkey = HotkeyPreset::from_index(idx);
                }
            });
            unsafe {
                InvalidateRect(hwnd, std::ptr::null(), 0);
            }
        }
        HitTarget::ToggleAutostart => {
            SETTINGS.with(|c| {
                if let Some(st) = c.borrow_mut().as_mut() {
                    st.cfg.auto_start = !st.cfg.auto_start;
                }
            });
            unsafe {
                InvalidateRect(hwnd, std::ptr::null(), 0);
            }
        }
        HitTarget::ToggleOverlay => {
            SETTINGS.with(|c| {
                if let Some(st) = c.borrow_mut().as_mut() {
                    st.cfg.show_overlay = !st.cfg.show_overlay;
                }
            });
            unsafe {
                InvalidateRect(hwnd, std::ptr::null(), 0);
            }
        }
        HitTarget::ToggleChime => {
            SETTINGS.with(|c| {
                if let Some(st) = c.borrow_mut().as_mut() {
                    st.cfg.play_chime = !st.cfg.play_chime;
                }
            });
            unsafe {
                InvalidateRect(hwnd, std::ptr::null(), 0);
            }
        }
        HitTarget::ToggleClipboard => {
            SETTINGS.with(|c| {
                if let Some(st) = c.borrow_mut().as_mut() {
                    st.cfg.restore_clipboard = !st.cfg.restore_clipboard;
                }
            });
            unsafe {
                InvalidateRect(hwnd, std::ptr::null(), 0);
            }
        }
        HitTarget::Save => {
            stash_current_inputs();
            let result = SETTINGS.with(|c| {
                c.borrow()
                    .as_ref()
                    .map(|s| (s.parent_hwnd, s.cfg.clone()))
            });
            if let Some((parent, cfg)) = result {
                if let Ok(mut slot) = SAVED_CONFIG.lock() {
                    *slot = Some(cfg);
                }
                unsafe {
                    PostMessageW(parent, WM_APP_SETTINGS_SAVED, 0, 0);
                    DestroyWindow(hwnd);
                }
            }
        }
        HitTarget::Cancel => unsafe {
            DestroyWindow(hwnd);
        },
    }
}

#[inline]
fn blend_over(dst: u32, sr: f32, sg: f32, sb: f32, sa: f32) -> u32 {
    let sa = sa.clamp(0.0, 1.0);
    if sa <= 0.001 {
        return dst;
    }
    let da = ((dst >> 24) & 0xFF) as f32 / 255.0;
    let dr = ((dst >> 16) & 0xFF) as f32 / 255.0;
    let dg = ((dst >> 8) & 0xFF) as f32 / 255.0;
    let db = (dst & 0xFF) as f32 / 255.0;

    let oa = sa + da * (1.0 - sa);
    let or = (sr * sa + dr * (1.0 - sa)).clamp(0.0, 1.0);
    let og = (sg * sa + dg * (1.0 - sa)).clamp(0.0, 1.0);
    let ob = (sb * sa + db * (1.0 - sa)).clamp(0.0, 1.0);

    (((oa * 255.0) as u32) << 24)
        | (((or * 255.0) as u32) << 16)
        | (((og * 255.0) as u32) << 8)
        | ((ob * 255.0) as u32)
}

#[inline]
fn sdf_rrect(px: f32, py: f32, r: RectF, rad: f32) -> f32 {
    let cx = (r.x0 + r.x1) * 0.5;
    let cy = (r.y0 + r.y1) * 0.5;
    let hx = (r.x1 - r.x0) * 0.5;
    let hy = (r.y1 - r.y0) * 0.5;
    let qx = (px - cx).abs() - hx + rad;
    let qy = (py - cy).abs() - hy + rad;
    (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - rad
}

fn fill_rrect(
    pixels: &mut [u32],
    r: RectF,
    rad: f32,
    fill: (f32, f32, f32, f32),
    border: Option<(f32, f32, f32, f32)>,
    top_sheen: f32,
) {
    let x0 = (r.x0.floor() as i32 - 2).max(0);
    let x1 = (r.x1.ceil() as i32 + 2).min(CLIENT_W - 1);
    let y0 = (r.y0.floor() as i32 - 2).max(0);
    let y1 = (r.y1.ceil() as i32 + 2).min(CLIENT_H - 1);
    let h = (r.y1 - r.y0).max(1.0);

    for y in y0..=y1 {
        let fy = y as f32 + 0.5;
        let row = (y * CLIENT_W) as usize;
        for x in x0..=x1 {
            let fx = x as f32 + 0.5;
            let d = sdf_rrect(fx, fy, r, rad);
            if d < 1.2 {
                let idx = row + x as usize;
                let inside = (1.0 - d).clamp(0.0, 1.0);
                pixels[idx] = blend_over(pixels[idx], fill.0, fill.1, fill.2, fill.3 * inside);

                if top_sheen > 0.0 {
                    let tf = (1.0 - ((fy - r.y0) / (h * 0.45)).clamp(0.0, 1.0)).powf(2.0);
                    pixels[idx] = blend_over(pixels[idx], 1.0, 1.0, 1.0, top_sheen * tf * inside);
                }

                if let Some(bc) = border {
                    let rim = (1.0 - (d + 0.6).abs() / 1.1).clamp(0.0, 1.0);
                    if rim > 0.0 {
                        pixels[idx] = blend_over(pixels[idx], bc.0, bc.1, bc.2, bc.3 * rim);
                    }
                }
            }
        }
    }
}

fn draw_apple_toggle(pixels: &mut [u32], right_x: f32, center_y: f32, on: bool, hovered: bool) {
    let track = RectF::new(right_x - 38.0, center_y - 11.0, right_x, center_y + 11.0);
    let fill = if on {
        if hovered {
            (0.16, 0.72, 0.98, 0.96)
        } else {
            (0.06, 0.64, 0.92, 0.94)
        }
    } else if hovered {
        (0.28, 0.34, 0.46, 0.72)
    } else {
        (0.20, 0.25, 0.35, 0.65)
    };
    let border = if on {
        Some((0.50, 0.86, 1.0, 0.55))
    } else {
        Some((1.0, 1.0, 1.0, 0.16))
    };
    fill_rrect(pixels, track, 11.0, fill, border, 0.12);

    // Crisp white circular macOS knob
    let knob_cx = if on { right_x - 11.0 } else { right_x - 27.0 };
    let knob_r = 8.2f32;
    let x0 = ((knob_cx - knob_r - 2.0).floor() as i32).max(0);
    let x1 = ((knob_cx + knob_r + 2.0).ceil() as i32).min(CLIENT_W - 1);
    let y0 = ((center_y - knob_r - 2.0).floor() as i32).max(0);
    let y1 = ((center_y + knob_r + 2.0).ceil() as i32).min(CLIENT_H - 1);
    for y in y0..=y1 {
        let fy = y as f32 + 0.5;
        let row = (y * CLIENT_W) as usize;
        for x in x0..=x1 {
            let fx = x as f32 + 0.5;
            let d = ((fx - knob_cx).powi(2) + (fy - center_y).powi(2)).sqrt() - knob_r;
            if d < 1.2 {
                let m = (1.0 - d).clamp(0.0, 1.0);
                pixels[row + x as usize] = blend_over(pixels[row + x as usize], 0.98, 0.99, 1.0, m);
            }
        }
    }
}

unsafe fn paint_settings(hdc: HDC) {
    let snap = SETTINGS.with(|c| {
        c.borrow().as_ref().map(|s| {
            (
                s.cfg.clone(),
                s.show_key,
                s.hover,
                s.font_title,
                s.font_section,
                s.font_body,
                s.font_small,
                s.font_bold,
            )
        })
    });
    let Some((cfg, show_key, hover, font_title, font_section, font_body, font_small, font_bold)) =
        snap
    else {
        return;
    };

    let mem_dc = CreateCompatibleDC(hdc);
    let mut bmi: BITMAPINFO = std::mem::zeroed();
    bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    bmi.bmiHeader.biWidth = CLIENT_W;
    bmi.bmiHeader.biHeight = -CLIENT_H;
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
    let pixels = std::slice::from_raw_parts_mut(bits_ptr as *mut u32, (CLIENT_W * CLIENT_H) as usize);

    // 1. Translucent smoked Liquid Glass backdrop (DWM Acrylic shines through!)
    for y in 0..CLIENT_H {
        let fy = y as f32;
        let row = (y * CLIENT_W) as usize;
        for x in 0..CLIENT_W {
            let fx = x as f32;
            let mut px = blend_over(0, 0.04, 0.06, 0.11, 0.48);

            // Subtle Apple-style ambient cyan-violet refraction glow at top
            let d1 = ((fx - 44.0).powi(2) + (fy - 36.0).powi(2)).sqrt();
            if d1 < 170.0 {
                let f = (1.0 - d1 / 170.0).powf(2.4) * 0.22;
                px = blend_over(px, 0.14, 0.82, 0.96, f);
            }
            let d2 = ((fx - 480.0).powi(2) + (fy - 40.0).powi(2)).sqrt();
            if d2 < 210.0 {
                let f = (1.0 - d2 / 210.0).powf(2.4) * 0.18;
                px = blend_over(px, 0.54, 0.36, 0.96, f);
            }

            // Glowing Svara header orb (x=40, y=42, r=13)
            let od = ((fx - 40.0).powi(2) + (fy - 42.0).powi(2)).sqrt();
            if od < 19.0 {
                let g = (1.0 - od / 19.0).powf(2.0) * 0.45;
                px = blend_over(px, 0.22, 0.78, 0.98, g);
                if od < 13.5 {
                    let m = (13.5 - od).clamp(0.0, 1.0);
                    let t = ((fx - 27.0) / 26.0).clamp(0.0, 1.0);
                    px = blend_over(px, 0.14 + t * 0.56, 0.84 - t * 0.42, 0.98, 0.95 * m);
                    let hd = ((fx - 36.0).powi(2) + (fy - 38.0).powi(2)).sqrt();
                    if hd < 5.0 {
                        let s = (1.0 - hd / 5.0).powf(2.0) * 0.65 * m;
                        px = blend_over(px, 1.0, 1.0, 1.0, s);
                    }
                }
            }

            pixels[row + x as usize] = px;
        }
    }

    // 2. Three clean Frosted Liquid Glass Cards
    for &card in &[CARD_ENGINE, CARD_VOICE, CARD_PREFS] {
        fill_rrect(
            pixels,
            card,
            14.0,
            (0.08, 0.11, 0.18, 0.62),
            Some((1.0, 1.0, 1.0, 0.16)),
            0.07,
        );
    }

    // 3. Speech Engine Segmented Control (4 pills inside recessed glass track)
    fill_rrect(
        pixels,
        RectF::new(38.0, 106.0, 502.0, 140.0),
        10.0,
        (0.04, 0.06, 0.11, 0.68),
        Some((1.0, 1.0, 1.0, 0.09)),
        0.0,
    );
    let sel_prov = cfg.provider.to_index();
    for i in 0..4 {
        let r = provider_seg_rect(i);
        let active = i == sel_prov;
        let hov = hover == HitTarget::Provider(i);
        if active {
            fill_rrect(
                pixels,
                RectF::new(r.x0 + 1.0, r.y0 + 1.0, r.x1 - 1.0, r.y1 - 1.0),
                8.0,
                (0.14, 0.54, 0.86, 0.82),
                Some((0.55, 0.88, 1.0, 0.55)),
                0.22,
            );
        } else if hov {
            fill_rrect(
                pixels,
                RectF::new(r.x0 + 1.0, r.y0 + 1.0, r.x1 - 1.0, r.y1 - 1.0),
                8.0,
                (1.0, 1.0, 1.0, 0.08),
                None,
                0.0,
            );
        }
    }

    // 4. "Get Free Key" pill + Input Shells + "Show/Hide" pill
    let get_key_hov = hover == HitTarget::GetFreeKey;
    fill_rrect(
        pixels,
        BTN_GET_KEY,
        12.0,
        if get_key_hov {
            (0.38, 0.30, 0.78, 0.88)
        } else {
            (0.28, 0.22, 0.62, 0.75)
        },
        Some((0.68, 0.56, 1.0, 0.55)),
        0.16,
    );

    // Input shells (matching exact dark background rgb(15, 22, 38) of our 2 native EDIT boxes)
    fill_rrect(
        pixels,
        INPUT_KEY_SHELL,
        8.0,
        (15.0 / 255.0, 22.0 / 255.0, 38.0 / 255.0, 0.96),
        Some((1.0, 1.0, 1.0, 0.16)),
        0.0,
    );
    fill_rrect(
        pixels,
        INPUT_MODEL_SHELL,
        8.0,
        (15.0 / 255.0, 22.0 / 255.0, 38.0 / 255.0, 0.96),
        Some((1.0, 1.0, 1.0, 0.16)),
        0.0,
    );

    let show_hov = hover == HitTarget::ShowHideKey;
    fill_rrect(
        pixels,
        BTN_SHOW_KEY,
        8.0,
        if show_hov {
            (0.22, 0.28, 0.42, 0.85)
        } else {
            (0.14, 0.19, 0.30, 0.75)
        },
        Some((1.0, 1.0, 1.0, 0.18)),
        0.10,
    );

    // 5. Language Segmented Control (3 segments)
    fill_rrect(
        pixels,
        RectF::new(38.0, 336.0, 502.0, 370.0),
        10.0,
        (0.04, 0.06, 0.11, 0.68),
        Some((1.0, 1.0, 1.0, 0.09)),
        0.0,
    );
    let sel_lang = cfg.language.to_index();
    for i in 0..3 {
        let r = lang_seg_rect(i);
        let active = i == sel_lang;
        let hov = hover == HitTarget::Language(i);
        if active {
            fill_rrect(
                pixels,
                RectF::new(r.x0 + 1.0, r.y0 + 1.0, r.x1 - 1.0, r.y1 - 1.0),
                8.0,
                (0.14, 0.54, 0.86, 0.82),
                Some((0.55, 0.88, 1.0, 0.55)),
                0.22,
            );
        } else if hov {
            fill_rrect(
                pixels,
                RectF::new(r.x0 + 1.0, r.y0 + 1.0, r.x1 - 1.0, r.y1 - 1.0),
                8.0,
                (1.0, 1.0, 1.0, 0.08),
                None,
                0.0,
            );
        }
    }

    // 6. Push-to-Talk Hotkey Chips (6 rounded pills)
    let sel_hk = cfg.hotkey.to_index();
    for i in 0..6 {
        let r = hotkey_chip_rect(i);
        let active = i == sel_hk;
        let hov = hover == HitTarget::Hotkey(i);
        let (fill, border, sheen) = if active {
            (
                (0.14, 0.54, 0.86, 0.82),
                Some((0.55, 0.88, 1.0, 0.55)),
                0.20,
            )
        } else if hov {
            (
                (0.18, 0.24, 0.36, 0.78),
                Some((1.0, 1.0, 1.0, 0.22)),
                0.08,
            )
        } else {
            (
                (0.06, 0.09, 0.16, 0.68),
                Some((1.0, 1.0, 1.0, 0.11)),
                0.04,
            )
        };
        fill_rrect(pixels, r, 8.0, fill, border, sheen);
    }

    // 7. Apple macOS Toggle Switches (2x2 clean grid)
    let toggles = [
        (0, cfg.auto_start, HitTarget::ToggleAutostart),
        (1, cfg.show_overlay, HitTarget::ToggleOverlay),
        (2, cfg.play_chime, HitTarget::ToggleChime),
        (3, cfg.restore_clipboard, HitTarget::ToggleClipboard),
    ];
    for (idx, on, tgt) in toggles {
        let r = toggle_row_rect(idx);
        draw_apple_toggle(pixels, r.x1, (r.y0 + r.y1) * 0.5, on, hover == tgt);
    }

    // 8. Footer Pill Buttons (Cancel + Save Changes)
    fill_rrect(
        pixels,
        BTN_CANCEL,
        10.0,
        if hover == HitTarget::Cancel {
            (0.22, 0.27, 0.38, 0.85)
        } else {
            (0.14, 0.18, 0.28, 0.72)
        },
        Some((1.0, 1.0, 1.0, 0.18)),
        0.10,
    );
    fill_rrect(
        pixels,
        BTN_SAVE,
        10.0,
        if hover == HitTarget::Save {
            (0.14, 0.70, 0.98, 0.96)
        } else {
            (0.06, 0.62, 0.92, 0.92)
        },
        Some((0.55, 0.90, 1.0, 0.65)),
        0.24,
    );

    // 9. Crisp Anti-Aliased Typography (with DT_NOPREFIX so '&' NEVER turns into '_')
    let white = (0.97, 0.98, 1.0);
    let muted = (0.58, 0.68, 0.80);
    let label_col = (0.86, 0.91, 0.96);
    let hint_col = (0.56, 0.80, 0.98);

    // Header
    draw_text_argb(hdc, pixels, "Svara (ස්වර)", font_title, RectF::new(62.0, 18.0, 320.0, 44.0), white, false);
    draw_text_argb(hdc, pixels, "Voice-to-Text · Sinhala & English · v2.0", font_small, RectF::new(62.0, 44.0, 420.0, 62.0), muted, false);

    // Card 1 texts
    draw_text_argb(hdc, pixels, "SPEECH ENGINE", font_section, RectF::new(40.0, 86.0, 240.0, 102.0), muted, false);
    for i in 0..4 {
        let col = if i == sel_prov { white } else { label_col };
        draw_text_argb(
            hdc,
            pixels,
            Provider::from_index(i).short_name(),
            if i == sel_prov { font_bold } else { font_body },
            provider_seg_rect(i),
            col,
            true,
        );
    }

    let (key_title, link_label, model_label, hint_text) = match cfg.provider {
        Provider::Groq => (
            "Groq API Key",
            "Get Free Groq Key ↗",
            "Model",
            "Free tier (~300ms) · Sign in at console.groq.com/keys → Create API Key → Paste above",
        ),
        Provider::Gemini => (
            "Gemini API Key",
            "Get Free Gemini Key ↗",
            "Model",
            "Free tier (Best Sinhala) · Sign in at aistudio.google.com/apikey → Create Key → Paste above",
        ),
        Provider::Deepgram => (
            "Deepgram API Key",
            "Get $200 Free Key ↗",
            "Model",
            "$200 free credit (~300ms) · Sign in at console.deepgram.com → Create Key → Paste above",
        ),
        Provider::CustomOpenAi => (
            "API Key (Optional)",
            "API Docs ↗",
            "Endpoint URL",
            "Enter any OpenAI-compatible /v1/audio/transcriptions URL above and click Save Changes",
        ),
    };

    draw_text_argb(hdc, pixels, key_title, font_bold, RectF::new(40.0, 152.0, 340.0, 172.0), label_col, false);
    draw_text_argb(hdc, pixels, link_label, font_small, BTN_GET_KEY, white, true);
    draw_text_argb(hdc, pixels, if show_key { "Hide" } else { "Show" }, font_small, BTN_SHOW_KEY, label_col, true);
    draw_text_argb(hdc, pixels, model_label, font_bold, RectF::new(40.0, 224.0, 128.0, 248.0), label_col, false);
    draw_text_argb(hdc, pixels, hint_text, font_small, RectF::new(40.0, 260.0, 502.0, 282.0), hint_col, false);

    // Card 2 texts
    draw_text_argb(hdc, pixels, "LANGUAGE", font_section, RectF::new(40.0, 318.0, 240.0, 334.0), muted, false);
    let lang_labels = ["Auto (SI + EN)", "සිංහල (Sinhala)", "English"];
    for (i, lbl) in lang_labels.iter().enumerate() {
        draw_text_argb(
            hdc,
            pixels,
            lbl,
            if i == sel_lang { font_bold } else { font_body },
            lang_seg_rect(i),
            if i == sel_lang { white } else { label_col },
            true,
        );
    }

    draw_text_argb(hdc, pixels, "PUSH-TO-TALK HOTKEY", font_section, RectF::new(40.0, 380.0, 260.0, 396.0), muted, false);
    let hk_labels = ["Right Alt", "Right Ctrl", "Ctrl+Spc", "Alt+Spc", "F9", "Caps Lock"];
    for (i, lbl) in hk_labels.iter().enumerate() {
        draw_text_argb(
            hdc,
            pixels,
            lbl,
            if i == sel_hk { font_bold } else { font_small },
            hotkey_chip_rect(i),
            if i == sel_hk { white } else { label_col },
            true,
        );
    }

    // Card 3 texts (Preferences)
    let pref_labels = [
        "Start with Windows",
        "Liquid Glass voice pill",
        "Subtle audio chime",
        "Restore clipboard",
    ];
    for (i, lbl) in pref_labels.iter().enumerate() {
        let mut r = toggle_row_rect(i);
        r.x1 -= 46.0;
        draw_text_argb(hdc, pixels, lbl, font_body, r, label_col, false);
    }

    // Footer texts
    draw_text_argb(hdc, pixels, "Hold your hotkey anywhere to dictate", font_small, RectF::new(26.0, 574.0, 300.0, 600.0), muted, false);
    draw_text_argb(hdc, pixels, "Cancel", font_body, BTN_CANCEL, label_col, true);
    draw_text_argb(hdc, pixels, "Save Changes", font_bold, BTN_SAVE, white, true);

    BitBlt(hdc, 0, 0, CLIENT_W, CLIENT_H, mem_dc, 0, 0, SRCCOPY);

    SelectObject(mem_dc, old_bm);
    DeleteObject(hbm as _);
    DeleteDC(mem_dc);
}

unsafe fn draw_text_argb(
    hdc: HDC,
    dst: &mut [u32],
    text: &str,
    font: HFONT,
    rect: RectF,
    color: (f32, f32, f32),
    centered: bool,
) {
    let text_dc = CreateCompatibleDC(hdc);
    let mut bmi: BITMAPINFO = std::mem::zeroed();
    bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    bmi.bmiHeader.biWidth = CLIENT_W;
    bmi.bmiHeader.biHeight = -CLIENT_H;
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
    let src = std::slice::from_raw_parts_mut(bits_ptr as *mut u32, (CLIENT_W * CLIENT_H) as usize);
    src.fill(0);

    let old_font = SelectObject(text_dc, font as _);
    SetBkMode(text_dc, TRANSPARENT as i32);
    SetTextColor(text_dc, 0x00FFFFFF);

    let wide = to_wide(text);
    let mut rc = rect.to_rect();
    let flags = DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | if centered { DT_CENTER } else { DT_LEFT };
    DrawTextW(text_dc, wide.as_ptr(), (wide.len() - 1) as i32, &mut rc, flags);

    let y0 = rc.top.max(0);
    let y1 = rc.bottom.min(CLIENT_H);
    let x0 = rc.left.max(0);
    let x1 = rc.right.min(CLIENT_W);
    for y in y0..y1 {
        let row = (y * CLIENT_W) as usize;
        for x in x0..x1 {
            let p = src[row + x as usize];
            if p != 0 {
                let r = ((p >> 16) & 0xFF) as f32 / 255.0;
                let g = ((p >> 8) & 0xFF) as f32 / 255.0;
                let b = (p & 0xFF) as f32 / 255.0;
                let cov = r.max(g).max(b);
                dst[row + x as usize] = blend_over(dst[row + x as usize], color.0, color.1, color.2, cov);
            }
        }
    }

    SelectObject(text_dc, old_font);
    SelectObject(text_dc, old_bm);
    DeleteObject(hbm as _);
    DeleteDC(text_dc);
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
    unsafe {
        SendMessageW(hwnd, WM_SETFONT, font as usize, 1);
    }
    glass::apply_dark_control_theme(hwnd);
    hwnd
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
