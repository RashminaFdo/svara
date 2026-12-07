use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::sync::Mutex;
use windows_sys::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreatePen, CreateRoundRectRgn, CreateSolidBrush, DeleteObject,
    DrawTextW, Ellipse, EndPaint, FillRect, InvalidateRect, RoundRect, SelectObject, SetBkMode,
    SetTextColor, SetWindowRgn, UpdateWindow, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS,
    DEFAULT_CHARSET, DEFAULT_PITCH, DT_LEFT, DT_SINGLELINE, DT_VCENTER, FF_SWISS, FW_SEMIBOLD,
    OUT_DEFAULT_PRECIS, PAINTSTRUCT, PS_SOLID, TRANSPARENT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetSystemMetrics, KillTimer,
    RegisterClassExW, SetLayeredWindowAttributes, SetTimer, SetWindowPos, ShowWindow,
    CS_HREDRAW, CS_VREDRAW, HWND_TOPMOST, LWA_ALPHA, SM_CXSCREEN, SM_CYSCREEN,
    SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE, WM_DESTROY, WM_PAINT, WM_TIMER, WNDCLASSEXW,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

const PILL_WIDTH: i32 = 250;
const PILL_HEIGHT: i32 = 40;
const TIMER_HIDE_ID: usize = 101;
const TIMER_PULSE_ID: usize = 102;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum OverlayStatus {
    Recording,
    Transcribing,
    Success,
    Error,
}

struct OverlayState {
    status: OverlayStatus,
    text: String,
    pulse_on: bool,
}

static OVERLAY_STATE: Mutex<OverlayState> = Mutex::new(OverlayState {
    status: OverlayStatus::Recording,
    text: String::new(),
    pulse_on: true,
});

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
}

pub struct FloatingOverlay {
    hwnd: HWND,
}

impl FloatingOverlay {
    pub fn create() -> Result<Self, String> {
        let class_name = to_wide("SvaraOverlayClass");
        let hinstance = unsafe { GetModuleHandleW(std::ptr::null()) };

        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(overlay_wnd_proc),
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

        let screen_w = unsafe { GetSystemMetrics(SM_CXSCREEN) };
        let screen_h = unsafe { GetSystemMetrics(SM_CYSCREEN) };
        let x = (screen_w - PILL_WIDTH) / 2;
        let y = screen_h - PILL_HEIGHT - 72;

        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_LAYERED
                    | WS_EX_TOPMOST
                    | WS_EX_TOOLWINDOW
                    | WS_EX_NOACTIVATE
                    | WS_EX_TRANSPARENT,
                class_name.as_ptr(),
                to_wide("Svara").as_ptr(),
                WS_POPUP,
                x,
                y,
                PILL_WIDTH,
                PILL_HEIGHT,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                hinstance,
                std::ptr::null(),
            )
        };

        if hwnd.is_null() {
            return Err("Failed to create overlay window".to_string());
        }

        unsafe {
            SetLayeredWindowAttributes(hwnd, 0, 238, LWA_ALPHA);
            let rgn = CreateRoundRectRgn(0, 0, PILL_WIDTH + 1, PILL_HEIGHT + 1, 20, 20);
            SetWindowRgn(hwnd, rgn, 1);
        }

        Ok(Self { hwnd })
    }

    pub fn show(&self, status: OverlayStatus, message: &str, auto_hide_ms: Option<u32>) {
        if let Ok(mut st) = OVERLAY_STATE.lock() {
            st.status = status;
            st.text = message.to_string();
            st.pulse_on = true;
        }

        unsafe {
            KillTimer(self.hwnd, TIMER_HIDE_ID);
            KillTimer(self.hwnd, TIMER_PULSE_ID);

            // Reposition in case display resolution changed
            let screen_w = GetSystemMetrics(SM_CXSCREEN);
            let screen_h = GetSystemMetrics(SM_CYSCREEN);
            let x = (screen_w - PILL_WIDTH) / 2;
            let y = screen_h - PILL_HEIGHT - 72;

            SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                x,
                y,
                PILL_WIDTH,
                PILL_HEIGHT,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            InvalidateRect(self.hwnd, std::ptr::null(), 1);
            UpdateWindow(self.hwnd);

            if status == OverlayStatus::Recording || status == OverlayStatus::Transcribing {
                SetTimer(self.hwnd, TIMER_PULSE_ID, 420, None);
            }
            if let Some(ms) = auto_hide_ms {
                SetTimer(self.hwnd, TIMER_HIDE_ID, ms, None);
            }
        }
    }

    pub fn hide(&self) {
        unsafe {
            KillTimer(self.hwnd, TIMER_HIDE_ID);
            KillTimer(self.hwnd, TIMER_PULSE_ID);
            ShowWindow(self.hwnd, SW_HIDE);
        }
    }
}

impl Drop for FloatingOverlay {
    fn drop(&mut self) {
        if !self.hwnd.is_null() {
            unsafe {
                DestroyWindow(self.hwnd);
            }
        }
    }
}

unsafe extern "system" fn overlay_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_TIMER => {
            if wparam == TIMER_HIDE_ID {
                KillTimer(hwnd, TIMER_HIDE_ID);
                KillTimer(hwnd, TIMER_PULSE_ID);
                ShowWindow(hwnd, SW_HIDE);
            } else if wparam == TIMER_PULSE_ID {
                if let Ok(mut st) = OVERLAY_STATE.lock() {
                    st.pulse_on = !st.pulse_on;
                }
                InvalidateRect(hwnd, std::ptr::null(), 0);
            }
            0
        }
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);

            let (status, text, pulse_on) = {
                if let Ok(st) = OVERLAY_STATE.lock() {
                    (st.status, st.text.clone(), st.pulse_on)
                } else {
                    (OverlayStatus::Recording, String::new(), true)
                }
            };

            let bg_brush = CreateSolidBrush(rgb(15, 23, 42)); // #0F172A
            let rc_full = RECT {
                left: 0,
                top: 0,
                right: PILL_WIDTH,
                bottom: PILL_HEIGHT,
            };
            FillRect(hdc, &rc_full, bg_brush);

            let border_color = match status {
                OverlayStatus::Recording => rgb(244, 63, 94),     // rose-500
                OverlayStatus::Transcribing => rgb(34, 211, 238), // cyan-400
                OverlayStatus::Success => rgb(16, 185, 129),      // emerald-500
                OverlayStatus::Error => rgb(245, 158, 11),        // amber-500
            };
            let pen = CreatePen(PS_SOLID as i32, 2, border_color);
            let old_pen = SelectObject(hdc, pen as _);
            let old_brush = SelectObject(hdc, bg_brush as _);
            RoundRect(hdc, 1, 1, PILL_WIDTH - 1, PILL_HEIGHT - 1, 20, 20);

            // Status dot
            let dot_color = match status {
                OverlayStatus::Recording => {
                    if pulse_on {
                        rgb(244, 63, 94)
                    } else {
                        rgb(159, 18, 57)
                    }
                }
                OverlayStatus::Transcribing => {
                    if pulse_on {
                        rgb(34, 211, 238)
                    } else {
                        rgb(139, 92, 246)
                    }
                }
                OverlayStatus::Success => rgb(16, 185, 129),
                OverlayStatus::Error => rgb(245, 158, 11),
            };
            let dot_brush = CreateSolidBrush(dot_color);
            let dot_pen = CreatePen(PS_SOLID as i32, 1, dot_color);
            SelectObject(hdc, dot_brush as _);
            SelectObject(hdc, dot_pen as _);
            Ellipse(hdc, 16, 14, 28, 26);

            // Text
            let font_name = to_wide("Segoe UI");
            let font = CreateFontW(
                -15,
                0,
                0,
                0,
                FW_SEMIBOLD as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET as u32,
                OUT_DEFAULT_PRECIS as u32,
                CLIP_DEFAULT_PRECIS as u32,
                CLEARTYPE_QUALITY as u32,
                (DEFAULT_PITCH | FF_SWISS) as u32,
                font_name.as_ptr(),
            );
            let old_font = SelectObject(hdc, font as _);
            SetBkMode(hdc, TRANSPARENT as i32);
            SetTextColor(hdc, rgb(241, 245, 249)); // slate-100

            let mut text_rect = RECT {
                left: 38,
                top: 0,
                right: PILL_WIDTH - 12,
                bottom: PILL_HEIGHT,
            };
            let wide_text = to_wide(&text);
            DrawTextW(
                hdc,
                wide_text.as_ptr(),
                (wide_text.len() - 1) as i32,
                &mut text_rect,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            );

            SelectObject(hdc, old_font);
            SelectObject(hdc, old_pen);
            SelectObject(hdc, old_brush);
            DeleteObject(font as _);
            DeleteObject(dot_brush as _);
            DeleteObject(dot_pen as _);
            DeleteObject(pen as _);
            DeleteObject(bg_brush as _);

            EndPaint(hwnd, &ps);
            0
        }
        WM_DESTROY => 0,
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
