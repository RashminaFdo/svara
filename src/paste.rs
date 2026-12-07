use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::thread;
use std::time::Duration;
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData,
};
use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP,
    VK_CONTROL, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_RCONTROL, VK_RMENU, VK_RSHIFT, VK_V,
};

const CF_UNICODETEXT: u32 = 13;

pub fn copy_to_clipboard(text: &str) -> Result<(), String> {
    set_clipboard_utf16(&encode_utf16_null(text))
}

/// Pastes UTF-16 text (including Sinhala Unicode) into the active cursor location
/// using clipboard + Ctrl+V, optionally restoring the user's previous clipboard.
pub fn paste_text(text: &str, restore_clipboard: bool) -> Result<(), String> {
    let previous = if restore_clipboard {
        get_clipboard_utf16()
    } else {
        None
    };

    let wide = encode_utf16_null(text);
    set_clipboard_utf16(&wide)?;

    // Ensure no lingering modifier keys interfere with Ctrl+V
    release_stuck_modifiers();
    thread::sleep(Duration::from_millis(15));

    send_ctrl_v();

    if let Some(prev_wide) = previous {
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(180));
            let _ = set_clipboard_utf16(&prev_wide);
        });
    }

    Ok(())
}

fn encode_utf16_null(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

fn get_clipboard_utf16() -> Option<Vec<u16>> {
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return None;
        }
        let handle = GetClipboardData(CF_UNICODETEXT);
        let result = if !handle.is_null() {
            let ptr = GlobalLock(handle) as *const u16;
            if !ptr.is_null() {
                let mut len = 0usize;
                while *ptr.add(len) != 0 {
                    len += 1;
                }
                let mut v = Vec::with_capacity(len + 1);
                v.extend_from_slice(std::slice::from_raw_parts(ptr, len + 1));
                GlobalUnlock(handle);
                Some(v)
            } else {
                None
            }
        } else {
            None
        };
        CloseClipboard();
        result
    }
}

fn set_clipboard_utf16(wide: &[u16]) -> Result<(), String> {
    unsafe {
        // Retry briefly if another app has the clipboard locked
        let mut opened = false;
        for _ in 0..8 {
            if OpenClipboard(std::ptr::null_mut()) != 0 {
                opened = true;
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        if !opened {
            return Err("Could not open clipboard".to_string());
        }

        EmptyClipboard();
        let bytes = wide.len() * 2;
        let hmem = GlobalAlloc(GMEM_MOVEABLE, bytes);
        if hmem.is_null() {
            CloseClipboard();
            return Err("GlobalAlloc failed".to_string());
        }

        let ptr = GlobalLock(hmem) as *mut u16;
        if ptr.is_null() {
            CloseClipboard();
            return Err("GlobalLock failed".to_string());
        }

        std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
        GlobalUnlock(hmem);

        if SetClipboardData(CF_UNICODETEXT, hmem).is_null() {
            CloseClipboard();
            return Err("SetClipboardData failed".to_string());
        }

        CloseClipboard();
        Ok(())
    }
}

fn make_key_input(vk: u16, flags: u32) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn release_stuck_modifiers() {
    let mods = [
        VK_RMENU,
        VK_LMENU,
        VK_RCONTROL,
        VK_LCONTROL,
        VK_RSHIFT,
        VK_LSHIFT,
    ];
    let mut inputs = Vec::new();
    for vk in mods {
        let down = unsafe { (GetAsyncKeyState(vk as i32) as u16 & 0x8000) != 0 };
        if down {
            inputs.push(make_key_input(vk, KEYEVENTF_KEYUP));
        }
    }
    if !inputs.is_empty() {
        unsafe {
            SendInput(
                inputs.len() as u32,
                inputs.as_ptr(),
                std::mem::size_of::<INPUT>() as i32,
            );
        }
    }
}

fn send_ctrl_v() {
    let inputs = [
        make_key_input(VK_CONTROL, 0),
        make_key_input(VK_V, 0),
        make_key_input(VK_V, KEYEVENTF_KEYUP),
        make_key_input(VK_CONTROL, KEYEVENTF_KEYUP),
    ];
    unsafe {
        SendInput(
            inputs.len() as u32,
            inputs.as_ptr(),
            std::mem::size_of::<INPUT>() as i32,
        );
    }
}
