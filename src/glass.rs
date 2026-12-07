use std::ffi::c_void;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Dwm::{
    DwmExtendFrameIntoClientArea, DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DWMWA_WINDOW_CORNER_PREFERENCE,
};
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows_sys::Win32::UI::Controls::MARGINS;

// Windows 11 DWMWA_SYSTEMBACKDROP_TYPE = 38
const DWMWA_SYSTEMBACKDROP_TYPE: u32 = 38;
const DWMSBT_TRANSIENTWINDOW: u32 = 3; // Acrylic live background blur
const DWMWCP_ROUND: u32 = 2;

#[repr(C)]
struct AccentPolicy {
    accent_state: u32,
    accent_flags: u32,
    gradient_color: u32, // 0xAABBGGRR
    animation_id: u32,
}

#[repr(C)]
struct WindowCompositionAttribData {
    attrib: u32,
    pv_data: *mut c_void,
    cb_data: usize,
}

const WCA_ACCENT_POLICY: u32 = 19;
const ACCENT_ENABLE_ACRYLICBLURBEHIND: u32 = 4;

type SetWindowCompositionAttributeFn =
    unsafe extern "system" fn(HWND, *mut WindowCompositionAttribData) -> i32;

type SetWindowThemeFn = unsafe extern "system" fn(HWND, *const u16, *const u16) -> i32;

/// Enables Windows 11 real-time frosted Acrylic Liquid Glass backdrop + rounded corners + dark mode.
/// `tint_aabbggrr` controls the acrylic tint color and opacity (e.g., `0x6616110D`).
pub fn enable_liquid_glass(hwnd: HWND, tint_aabbggrr: u32, extend_full_frame: bool) {
    unsafe {
        // 1. Immersive dark mode (dark title bar / chrome)
        let dark: u32 = 1;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
            &dark as *const u32 as *const c_void,
            std::mem::size_of::<u32>() as u32,
        );

        // 2. Rounded window corners (Windows 11)
        let corner: u32 = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE as u32,
            &corner as *const u32 as *const c_void,
            std::mem::size_of::<u32>() as u32,
        );

        // 3. Extend DWM glass sheet across entire client area
        if extend_full_frame {
            let margins = MARGINS {
                cxLeftWidth: -1,
                cxRightWidth: -1,
                cyTopHeight: -1,
                cyBottomHeight: -1,
            };
            let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);
        }

        // 4. Enable Windows 11 Acrylic backdrop via DWMWA_SYSTEMBACKDROP_TYPE
        let backdrop: u32 = DWMSBT_TRANSIENTWINDOW;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE,
            &backdrop as *const u32 as *const c_void,
            std::mem::size_of::<u32>() as u32,
        );

        // 5. Also apply SetWindowCompositionAttribute (Acrylic Blur Behind) so popup / frameless
        //    windows get full real-time background-reactive blur on both Windows 10 & Windows 11.
        apply_acrylic_composition(hwnd, tint_aabbggrr);
    }
}

pub fn apply_acrylic_composition(hwnd: HWND, tint_aabbggrr: u32) {
    unsafe {
        let user32_name: Vec<u16> = "user32.dll\0".encode_utf16().collect();
        let hmod = GetModuleHandleW(user32_name.as_ptr());
        if hmod.is_null() {
            return;
        }
        let proc = GetProcAddress(hmod, b"SetWindowCompositionAttribute\0".as_ptr());
        if let Some(f) = proc {
            let func: SetWindowCompositionAttributeFn = std::mem::transmute(f);
            let mut policy = AccentPolicy {
                accent_state: ACCENT_ENABLE_ACRYLICBLURBEHIND,
                accent_flags: 2, // Draw all borders smoothly
                gradient_color: tint_aabbggrr,
                animation_id: 0,
            };
            let mut data = WindowCompositionAttribData {
                attrib: WCA_ACCENT_POLICY,
                pv_data: &mut policy as *mut AccentPolicy as *mut c_void,
                cb_data: std::mem::size_of::<AccentPolicy>(),
            };
            func(hwnd, &mut data);
        }
    }
}

/// Applies Windows 11 DarkMode_Explorer theme to a standard Win32 control (ComboBox, Edit, Scrollbar).
pub fn apply_dark_control_theme(hwnd: HWND) {
    unsafe {
        let uxtheme_name: Vec<u16> = "uxtheme.dll\0".encode_utf16().collect();
        let hmod = LoadLibraryW(uxtheme_name.as_ptr());
        if hmod.is_null() {
            return;
        }
        let proc = GetProcAddress(hmod, b"SetWindowTheme\0".as_ptr());
        if let Some(f) = proc {
            let func: SetWindowThemeFn = std::mem::transmute(f);
            let theme: Vec<u16> = "DarkMode_Explorer\0".encode_utf16().collect();
            func(hwnd, theme.as_ptr(), std::ptr::null());
        }
    }
}
