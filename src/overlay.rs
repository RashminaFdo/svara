use crate::audio::{self, NUM_BANDS};
use crate::glass;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::sync::Mutex;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleDC, CreateDIBSection, CreateFontW, CreateRoundRectRgn,
    DeleteDC, DeleteObject, DrawTextW, EndPaint, InvalidateRect, SelectObject, SetBkMode,
    SetTextColor, SetWindowRgn, UpdateWindow, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH, DIB_RGB_COLORS,
    DT_CENTER, DT_SINGLELINE, DT_VCENTER, FF_SWISS, FW_SEMIBOLD, OUT_DEFAULT_PRECIS, PAINTSTRUCT,
    SRCCOPY, TRANSPARENT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetSystemMetrics, KillTimer,
    RegisterClassExW, SetTimer, SetWindowPos, ShowWindow, CS_HREDRAW, CS_VREDRAW, HWND_TOPMOST,
    SM_CXSCREEN, SM_CYSCREEN, SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE, WM_DESTROY, WM_ERASEBKGND,
    WM_PAINT, WM_TIMER, WNDCLASSEXW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT, WS_POPUP,
};

const PILL_W: i32 = 316;
const PILL_H: i32 = 58;
const TIMER_HIDE_ID: usize = 101;
const TIMER_ANIM_ID: usize = 102;
const NUM_VIS_BARS: usize = 9;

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
    phase: f32,
    smooth_vol: f32,
    smooth_bars: [f32; NUM_VIS_BARS],
}

static OVERLAY_STATE: Mutex<OverlayState> = Mutex::new(OverlayState {
    status: OverlayStatus::Recording,
    text: String::new(),
    phase: 0.0,
    smooth_vol: 0.0,
    smooth_bars: [0.0; NUM_VIS_BARS],
});

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

pub struct FloatingOverlay {
    hwnd: HWND,
}

impl FloatingOverlay {
    pub fn create() -> Result<Self, String> {
        let class_name = to_wide("SvaraLiquidGlassPillClass");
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
        let x = (screen_w - PILL_W) / 2;
        let y = screen_h - PILL_H - 68;

        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
                class_name.as_ptr(),
                to_wide("Svara").as_ptr(),
                WS_POPUP,
                x,
                y,
                PILL_W,
                PILL_H,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                hinstance,
                std::ptr::null(),
            )
        };

        if hwnd.is_null() {
            return Err("Failed to create overlay window".to_string());
        }

        // Apply true Windows 11/10 real-time background-reactive Acrylic Liquid Glass + capsule shape
        unsafe {
            let rgn = CreateRoundRectRgn(0, 0, PILL_W + 1, PILL_H + 1, PILL_H, PILL_H);
            SetWindowRgn(hwnd, rgn, 1);
        }
        // Subtle translucent dark frosted glass tint (0xAABBGGRR: alpha=0x48, deep slate-indigo)
        glass::enable_liquid_glass(hwnd, 0x481B120C, true);

        Ok(Self { hwnd })
    }

    pub fn show(&self, status: OverlayStatus, message: &str, auto_hide_ms: Option<u32>) {
        if let Ok(mut st) = OVERLAY_STATE.lock() {
            st.status = status;
            st.text = message.to_string();
            if status == OverlayStatus::Recording {
                st.smooth_vol = 0.08;
                st.smooth_bars = [0.06; NUM_VIS_BARS];
            }
        }

        unsafe {
            KillTimer(self.hwnd, TIMER_HIDE_ID);
            KillTimer(self.hwnd, TIMER_ANIM_ID);

            let screen_w = GetSystemMetrics(SM_CXSCREEN);
            let screen_h = GetSystemMetrics(SM_CYSCREEN);
            let x = (screen_w - PILL_W) / 2;
            let y = screen_h - PILL_H - 68;

            SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                x,
                y,
                PILL_W,
                PILL_H,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            InvalidateRect(self.hwnd, std::ptr::null(), 0);
            UpdateWindow(self.hwnd);

            // 60fps fluid animation timer ONLY while visible (0% CPU when hidden!)
            if status == OverlayStatus::Recording || status == OverlayStatus::Transcribing {
                SetTimer(self.hwnd, TIMER_ANIM_ID, 16, None);
            }
            if let Some(ms) = auto_hide_ms {
                SetTimer(self.hwnd, TIMER_HIDE_ID, ms, None);
            }
        }
    }

    pub fn hide(&self) {
        unsafe {
            KillTimer(self.hwnd, TIMER_HIDE_ID);
            KillTimer(self.hwnd, TIMER_ANIM_ID);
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
        WM_ERASEBKGND => 1, // Avoid flicker; we paint the full 32-bit premultiplied glass buffer
        WM_TIMER => {
            if wparam == TIMER_HIDE_ID {
                KillTimer(hwnd, TIMER_HIDE_ID);
                KillTimer(hwnd, TIMER_ANIM_ID);
                ShowWindow(hwnd, SW_HIDE);
            } else if wparam == TIMER_ANIM_ID {
                step_animation();
                InvalidateRect(hwnd, std::ptr::null(), 0);
            }
            0
        }
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            paint_liquid_glass_pill(hdc);
            EndPaint(hwnd, &ps);
            0
        }
        WM_DESTROY => 0,
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn step_animation() {
    let live_vol = audio::live_volume();
    let live_bands = audio::live_bands();

    if let Ok(mut st) = OVERLAY_STATE.lock() {
        // Advance phase faster when speaking louder -> organic AI liquid motion
        let speed = match st.status {
            OverlayStatus::Recording => 0.08 + st.smooth_vol * 0.24,
            OverlayStatus::Transcribing => 0.14,
            _ => 0.05,
        };
        st.phase += speed;

        if st.status == OverlayStatus::Recording {
            // Fast attack, smooth liquid release
            let alpha_v = if live_vol > st.smooth_vol { 0.42 } else { 0.16 };
            st.smooth_vol += (live_vol - st.smooth_vol) * alpha_v;

            // Map 7 frequency bands symmetrically across 9 bars with center emphasis
            let map_idx: [usize; NUM_VIS_BARS] = [0, 1, 2, 4, 3, 5, 2, 6, 1];
            let envelope: [f32; NUM_VIS_BARS] = [0.58, 0.78, 0.94, 1.0, 1.08, 1.0, 0.94, 0.78, 0.58];
            for i in 0..NUM_VIS_BARS {
                let b = live_bands[map_idx[i].min(NUM_BANDS - 1)];
                // Subtle organic shimmer even during pauses, huge dramatic response when loud
                let idle_breath = 0.07 + 0.04 * (st.phase * 1.4 + i as f32 * 0.7).sin().abs();
                let target = (idle_breath + b * envelope[i] * (0.72 + st.smooth_vol * 0.48)).clamp(0.06, 1.0);
                let a = if target > st.smooth_bars[i] { 0.46 } else { 0.18 };
                st.smooth_bars[i] += (target - st.smooth_bars[i]) * a;
            }
        } else if st.status == OverlayStatus::Transcribing {
            st.smooth_vol += (0.45 - st.smooth_vol) * 0.12;
            for i in 0..NUM_VIS_BARS {
                let wave = ((st.phase * 1.6 - i as f32 * 0.55).sin() * 0.5 + 0.5).powf(1.5);
                let target = 0.14 + wave * 0.62;
                st.smooth_bars[i] += (target - st.smooth_bars[i]) * 0.25;
            }
        }
    }
}

/// Renders the entire macOS Liquid Glass capsule + Grok/Siri-style audio-reactive AI orb
/// + 9-bar liquid soundwave + razor-sharp ClearType status label into a 32-bit premultiplied DIB.
unsafe fn paint_liquid_glass_pill(hdc: windows_sys::Win32::Graphics::Gdi::HDC) {
    let (status, text, phase, vol, bars) = {
        if let Ok(st) = OVERLAY_STATE.lock() {
            (st.status, st.text.clone(), st.phase, st.smooth_vol, st.smooth_bars)
        } else {
            (
                OverlayStatus::Recording,
                String::new(),
                0.0,
                0.0,
                [0.1; NUM_VIS_BARS],
            )
        }
    };

    let mem_dc = CreateCompatibleDC(hdc);
    let mut bmi: BITMAPINFO = std::mem::zeroed();
    bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    bmi.bmiHeader.biWidth = PILL_W;
    bmi.bmiHeader.biHeight = -PILL_H; // top-down DIB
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
    let pixels = std::slice::from_raw_parts_mut(bits_ptr as *mut u32, (PILL_W * PILL_H) as usize);

    // 1. Render Liquid Glass surface, top refraction sheen, rim glow, AI orb, and reactive bars
    render_glass_pixels(pixels, status, phase, vol, &bars);

    // 2. Render razor-sharp label text cleanly (full width when bars are hidden on Success/Error)
    let label_left = match status {
        OverlayStatus::Recording | OverlayStatus::Transcribing => 194,
        OverlayStatus::Success | OverlayStatus::Error => 54,
    };
    let label_rect = RECT {
        left: label_left,
        top: 0,
        right: PILL_W - 14,
        bottom: PILL_H,
    };
    draw_crisp_text_onto_argb(hdc, pixels, PILL_W, PILL_H, &text, label_rect);

    BitBlt(hdc, 0, 0, PILL_W, PILL_H, mem_dc, 0, 0, SRCCOPY);

    SelectObject(mem_dc, old_bm);
    DeleteObject(hbm as _);
    DeleteDC(mem_dc);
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

    let out_a = sa + da * (1.0 - sa);
    let out_r = (sr * sa + dr * (1.0 - sa)).clamp(0.0, 1.0);
    let out_g = (sg * sa + dg * (1.0 - sa)).clamp(0.0, 1.0);
    let out_b = (sb * sa + db * (1.0 - sa)).clamp(0.0, 1.0);

    (((out_a * 255.0) as u32) << 24)
        | (((out_r * 255.0) as u32) << 16)
        | (((out_g * 255.0) as u32) << 8)
        | ((out_b * 255.0) as u32)
}

#[inline]
fn sdf_rounded_box(px: f32, py: f32, cx: f32, cy: f32, hx: f32, hy: f32, r: f32) -> f32 {
    let qx = (px - cx).abs() - hx + r;
    let qy = (py - cy).abs() - hy + r;
    let out_len = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
    out_len + qx.max(qy).min(0.0) - r
}

fn render_glass_pixels(
    pixels: &mut [u32],
    status: OverlayStatus,
    phase: f32,
    vol: f32,
    bars: &[f32; NUM_VIS_BARS],
) {
    let w = PILL_W as f32;
    let h = PILL_H as f32;
    let cx = w * 0.5;
    let cy = h * 0.5;
    let radius = h * 0.5;

    // Orb center & audio-reactive radius
    let orb_cx = 31.0f32;
    let orb_cy = cy;
    let orb_r = match status {
        OverlayStatus::Recording => 10.5 + vol * 7.5,
        OverlayStatus::Transcribing => 12.0 + (phase * 1.8).sin() * 1.8,
        OverlayStatus::Success => 12.5,
        OverlayStatus::Error => 12.0,
    };

    // Accent palette based on status
    let (acc_r, acc_g, acc_b) = match status {
        OverlayStatus::Recording => {
            // Shifts from electric cyan -> neon violet -> radiant rose-white as you speak louder!
            let t = vol.clamp(0.0, 1.0);
            (
                0.15 + t * 0.80,
                0.82 - t * 0.42 + t * t * 0.35,
                0.96 - t * 0.16,
            )
        }
        OverlayStatus::Transcribing => (0.22, 0.78, 0.98),
        OverlayStatus::Success => (0.10, 0.84, 0.56),
        OverlayStatus::Error => (0.98, 0.62, 0.12),
    };

    // Pass 1: Liquid Glass base tint, top specular refraction, rim light, and AI orb glow
    for y in 0..PILL_H {
        let fy = y as f32 + 0.5;
        let row_off = (y * PILL_W) as usize;
        for x in 0..PILL_W {
            let fx = x as f32 + 0.5;
            let d = sdf_rounded_box(fx, fy, cx, cy, cx - 1.0, cy - 1.0, radius - 1.0);
            if d > 1.0 {
                pixels[row_off + x as usize] = 0;
                continue;
            }
            let mask = (1.0 - d).clamp(0.0, 1.0);

            // Translucent smoked liquid glass base (lets DWM live Acrylic blur shine through!)
            let mut px = blend_over(0, 0.06, 0.08, 0.14, 0.46 * mask);

            // macOS Liquid Glass top-edge specular refraction curve
            let top_grad = (1.0 - (fy / (h * 0.52))).clamp(0.0, 1.0).powf(2.2);
            let sheen_alpha = (0.16 + vol * 0.08) * top_grad * mask;
            px = blend_over(px, 0.90, 0.96, 1.0, sheen_alpha);

            // Subtle ambient reactive aura inside the glass coming from the AI orb
            let dx = fx - orb_cx;
            let dy = fy - orb_cy;
            let dist = (dx * dx + dy * dy).sqrt();
            let aura_r = 46.0 + vol * 44.0;
            if dist < aura_r {
                let falloff = (1.0 - dist / aura_r).powf(2.4);
                let aura_a = (0.24 + vol * 0.32) * falloff * mask;
                px = blend_over(px, acc_r, acc_g, acc_b, aura_a);
            }

            // Grok / Siri-style living plasma AI orb
            let angle = dy.atan2(dx);
            let wobble = match status {
                OverlayStatus::Recording => {
                    let w1 = (angle * 3.0 + phase * 2.1).sin() * (0.6 + vol * 2.6);
                    let w2 = (angle * 5.0 - phase * 1.5).cos() * (0.4 + vol * 1.4);
                    w1 + w2
                }
                OverlayStatus::Transcribing => (angle * 3.0 + phase * 2.4).sin() * 1.5,
                _ => 0.0,
            };
            let eff_r = orb_r + wobble;
            if dist < eff_r + 6.0 {
                // Soft outer bloom
                let glow = (1.0 - (dist / (eff_r + 6.0))).clamp(0.0, 1.0).powf(2.0);
                px = blend_over(px, acc_r, acc_g, acc_b, glow * (0.55 + vol * 0.35));

                // Crisp luminous plasma core with swirling cyan/violet/magenta shift
                if dist < eff_r + 1.0 {
                    let core_m = (eff_r + 1.0 - dist).clamp(0.0, 1.0);
                    let swirl = (angle * 2.0 + phase * 2.2 + dist * 0.15).sin() * 0.5 + 0.5;
                    let (cr, cg, cb): (f32, f32, f32) = match status {
                        OverlayStatus::Recording => (
                            0.18 + swirl * 0.65 + vol * 0.17,
                            0.88 - swirl * 0.46 + vol * 0.15,
                            0.98,
                        ),
                        OverlayStatus::Transcribing => (
                            0.14 + swirl * 0.48,
                            0.84 - swirl * 0.24,
                            0.98,
                        ),
                        OverlayStatus::Success => (0.12, 0.90, 0.60),
                        OverlayStatus::Error => (0.98, 0.65, 0.15),
                    };
                    px = blend_over(px, cr.min(1.0), cg.min(1.0), cb.min(1.0), 0.92 * core_m);

                    // Specular white highlight droplet inside the orb (glassy 3D feel)
                    let hx = fx - (orb_cx - 3.2);
                    let hy = fy - (orb_cy - 3.5);
                    let hd = (hx * hx + hy * hy).sqrt();
                    if hd < 5.5 {
                        let spec = (1.0 - hd / 5.5).powf(2.0) * 0.72 * core_m;
                        px = blend_over(px, 1.0, 1.0, 1.0, spec);
                    }
                }
            }

            // Luminous Liquid Glass border rim (brightest at top & reactive to loudness)
            let rim = (1.0 - (d + 1.1).abs() / 1.45).clamp(0.0, 1.0);
            if rim > 0.0 {
                let top_boost = (1.0 - fy / h).clamp(0.0, 1.0);
                let rim_r = 0.75 + acc_r * 0.25;
                let rim_g = 0.85 + acc_g * 0.15;
                let rim_b = 0.95 + acc_b * 0.05;
                let rim_a = rim * (0.28 + top_boost * 0.36 + vol * 0.26);
                px = blend_over(px, rim_r, rim_g, rim_b, rim_a);
            }

            pixels[row_off + x as usize] = px;
        }
    }

    // Pass 2: 9-bar audio-reactive liquid waveform capsules
    if status == OverlayStatus::Recording || status == OverlayStatus::Transcribing {
        let start_x = 64.0f32;
        let spacing = 14.0f32;
        let bar_half_w = 2.6f32;
        let max_half_h = 19.5f32;

        for (i, &val) in bars.iter().enumerate() {
            let bx = start_x + i as f32 * spacing;
            let bh = (3.5 + val * max_half_h).clamp(3.5, max_half_h);
            let t = i as f32 / (NUM_VIS_BARS - 1) as f32;

            // Smooth iridescent gradient across bars: electric cyan -> violet -> neon rose
            let (br, bg, bb) = if status == OverlayStatus::Transcribing {
                (0.22 + t * 0.35, 0.84 - t * 0.25, 0.98)
            } else {
                (
                    (0.14 + t * 0.78 + vol * 0.12).min(1.0),
                    (0.86 - t * 0.44 + vol * 0.10).min(1.0),
                    (0.98 - t * 0.14).min(1.0),
                )
            };

            let x0 = ((bx - bar_half_w - 3.0).floor() as i32).max(0);
            let x1 = ((bx + bar_half_w + 3.0).ceil() as i32).min(PILL_W - 1);
            let y0 = ((cy - bh - 3.0).floor() as i32).max(0);
            let y1 = ((cy + bh + 3.0).ceil() as i32).min(PILL_H - 1);

            for y in y0..=y1 {
                let fy = y as f32 + 0.5;
                let row_off = (y * PILL_W) as usize;
                for x in x0..=x1 {
                    let fx = x as f32 + 0.5;
                    let d = sdf_rounded_box(fx, fy, bx, cy, bar_half_w, bh, bar_half_w);
                    if d < 2.6 {
                        let idx = row_off + x as usize;
                        // Soft neon glow around each bar
                        let glow = ((2.6 - d) / 2.6).clamp(0.0, 1.0).powf(2.0);
                        pixels[idx] = blend_over(pixels[idx], br, bg, bb, glow * (0.28 + val * 0.28));
                        // Crisp glass capsule fill
                        if d < 1.0 {
                            let m = (1.0 - d).clamp(0.0, 1.0);
                            let shine = (1.0 - ((fy - (cy - bh)) / (bh * 2.0)).clamp(0.0, 1.0)) * 0.35;
                            pixels[idx] = blend_over(
                                pixels[idx],
                                (br + shine).min(1.0),
                                (bg + shine).min(1.0),
                                (bb + shine).min(1.0),
                                (0.78 + val * 0.22) * m,
                            );
                        }
                    }
                }
            }
        }
    }
}

/// Draws crisp anti-aliased white text onto our 32-bit premultiplied ARGB buffer
/// by rendering onto a black scratch DIB and extracting per-pixel coverage cleanly.
unsafe fn draw_crisp_text_onto_argb(
    hdc: windows_sys::Win32::Graphics::Gdi::HDC,
    dst: &mut [u32],
    w: i32,
    h: i32,
    text: &str,
    mut rect: RECT,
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

    let font = CreateFontW(
        -14,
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
        to_wide("Segoe UI").as_ptr(),
    );
    let old_font = SelectObject(text_dc, font as _);
    SetBkMode(text_dc, TRANSPARENT as i32);
    SetTextColor(text_dc, 0x00FFFFFF);

    let wide = to_wide(text);
    DrawTextW(
        text_dc,
        wide.as_ptr(),
        (wide.len() - 1) as i32,
        &mut rect,
        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
    );

    // Composite anti-aliased white text onto dst with proper premultiplied alpha
    let x0 = rect.left.max(0);
    let x1 = rect.right.min(w);
    let y0 = rect.top.max(0);
    let y1 = rect.bottom.min(h);
    for y in y0..y1 {
        let row = (y * w) as usize;
        for x in x0..x1 {
            let p = src[row + x as usize];
            if p != 0 {
                let r = ((p >> 16) & 0xFF) as f32 / 255.0;
                let g = ((p >> 8) & 0xFF) as f32 / 255.0;
                let b = (p & 0xFF) as f32 / 255.0;
                let cov = r.max(g).max(b);
                dst[row + x as usize] = blend_over(dst[row + x as usize], 0.95, 0.97, 1.0, cov);
            }
        }
    }

    SelectObject(text_dc, old_font);
    SelectObject(text_dc, old_bm);
    DeleteObject(font as _);
    DeleteObject(hbm as _);
    DeleteDC(text_dc);
}
