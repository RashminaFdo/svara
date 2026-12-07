use crate::config::HotkeyPreset;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU8, Ordering};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_CAPITAL, VK_CONTROL, VK_F9, VK_LCONTROL, VK_LMENU, VK_MENU, VK_RCONTROL,
    VK_RMENU, VK_SPACE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, PostMessageW, SetWindowsHookExW, UnhookWindowsHookEx, HHOOK, KBDLLHOOKSTRUCT,
    WH_KEYBOARD_LL, WM_APP, WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP,
};

pub const WM_APP_HOTKEY_DOWN: u32 = WM_APP + 10;
pub const WM_APP_HOTKEY_UP: u32 = WM_APP + 11;

static TARGET_HWND: AtomicIsize = AtomicIsize::new(0);
static ACTIVE_PRESET: AtomicU8 = AtomicU8::new(0);
static IS_HELD: AtomicBool = AtomicBool::new(false);
static HOOK_ENABLED: AtomicBool = AtomicBool::new(true);

pub struct HotkeyHook {
    hhook: HHOOK,
}

impl HotkeyHook {
    pub fn install(hwnd: HWND, preset: HotkeyPreset) -> Result<Self, String> {
        TARGET_HWND.store(hwnd as isize, Ordering::SeqCst);
        set_preset(preset);
        IS_HELD.store(false, Ordering::SeqCst);
        HOOK_ENABLED.store(true, Ordering::SeqCst);

        let hhook = unsafe {
            SetWindowsHookExW(WH_KEYBOARD_LL, Some(ll_keyboard_proc), std::ptr::null_mut(), 0)
        };
        if hhook.is_null() {
            return Err("Failed to install low-level keyboard hook".to_string());
        }
        Ok(Self { hhook })
    }
}

impl Drop for HotkeyHook {
    fn drop(&mut self) {
        if !self.hhook.is_null() {
            unsafe {
                UnhookWindowsHookEx(self.hhook);
            }
        }
    }
}

pub fn set_preset(preset: HotkeyPreset) {
    ACTIVE_PRESET.store(preset.to_index() as u8, Ordering::SeqCst);
    IS_HELD.store(false, Ordering::SeqCst);
}

pub fn set_enabled(enabled: bool) {
    HOOK_ENABLED.store(enabled, Ordering::SeqCst);
    if !enabled {
        IS_HELD.store(false, Ordering::SeqCst);
    }
}

fn is_key_down(vk: u16) -> bool {
    unsafe { (GetAsyncKeyState(vk as i32) as u16 & 0x8000) != 0 }
}

unsafe extern "system" fn ll_keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 && HOOK_ENABLED.load(Ordering::Relaxed) {
        let kb = &*(lparam as *const KBDLLHOOKSTRUCT);
        // Ignore injected keys (e.g. our own SendInput Ctrl+V)
        const LLKHF_INJECTED: u32 = 0x10;
        if (kb.flags & LLKHF_INJECTED) == 0 {
            let vk = kb.vkCode as u16;
            let is_down = wparam as u32 == WM_KEYDOWN || wparam as u32 == WM_SYSKEYDOWN;
            let is_up = wparam as u32 == WM_KEYUP || wparam as u32 == WM_SYSKEYUP;

            let preset = HotkeyPreset::from_index(ACTIVE_PRESET.load(Ordering::Relaxed) as usize);

            let (matched_down, matched_up, consume) = match preset {
                HotkeyPreset::RightAlt => {
                    let is_key = vk == VK_RMENU;
                    (is_key && is_down, is_key && is_up, is_key)
                }
                HotkeyPreset::RightCtrl => {
                    let is_key = vk == VK_RCONTROL;
                    (is_key && is_down, is_key && is_up, is_key)
                }
                HotkeyPreset::F9 => {
                    let is_key = vk == VK_F9;
                    (is_key && is_down, is_key && is_up, is_key)
                }
                HotkeyPreset::CapsLock => {
                    let is_key = vk == VK_CAPITAL;
                    (is_key && is_down, is_key && is_up, is_key)
                }
                HotkeyPreset::CtrlSpace => {
                    let ctrl_down =
                        is_key_down(VK_CONTROL) || is_key_down(VK_LCONTROL) || is_key_down(VK_RCONTROL);
                    let down = vk == VK_SPACE && is_down && ctrl_down;
                    let up = is_up
                        && IS_HELD.load(Ordering::Relaxed)
                        && (vk == VK_SPACE || vk == VK_LCONTROL || vk == VK_RCONTROL || vk == VK_CONTROL);
                    let consume_key = vk == VK_SPACE && (ctrl_down || IS_HELD.load(Ordering::Relaxed));
                    (down, up, consume_key)
                }
                HotkeyPreset::AltSpace => {
                    let alt_down =
                        is_key_down(VK_MENU) || is_key_down(VK_LMENU) || is_key_down(VK_RMENU);
                    let down = vk == VK_SPACE && is_down && alt_down;
                    let up = is_up
                        && IS_HELD.load(Ordering::Relaxed)
                        && (vk == VK_SPACE || vk == VK_LMENU || vk == VK_RMENU || vk == VK_MENU);
                    let consume_key = vk == VK_SPACE && (alt_down || IS_HELD.load(Ordering::Relaxed));
                    (down, up, consume_key)
                }
            };

            if matched_down {
                if !IS_HELD.swap(true, Ordering::SeqCst) {
                    let hwnd = TARGET_HWND.load(Ordering::Relaxed) as HWND;
                    if !hwnd.is_null() {
                        PostMessageW(hwnd, WM_APP_HOTKEY_DOWN, 0, 0);
                    }
                }
                if consume {
                    return 1;
                }
            } else if matched_up {
                if IS_HELD.swap(false, Ordering::SeqCst) {
                    let hwnd = TARGET_HWND.load(Ordering::Relaxed) as HWND;
                    if !hwnd.is_null() {
                        PostMessageW(hwnd, WM_APP_HOTKEY_UP, 0, 0);
                    }
                }
                if consume {
                    return 1;
                }
            } else if IS_HELD.load(Ordering::Relaxed) && consume {
                return 1;
            }
        }
    }

    CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam)
}
