use crate::config::{AppConfig, Language, Provider};
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use windows_sys::Win32::Foundation::{HWND, POINT};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyIcon, DestroyMenu, GetCursorPos, LoadImageW,
    PostMessageW, SetForegroundWindow, TrackPopupMenu, HICON, IMAGE_ICON, LR_DEFAULTSIZE,
    MF_CHECKED, MF_GRAYED, MF_POPUP, MF_SEPARATOR, MF_STRING, TPM_BOTTOMALIGN, TPM_LEFTALIGN,
    WM_APP, WM_NULL,
};

pub const WM_APP_TRAY: u32 = WM_APP + 1;

pub const ID_LANG_AUTO: usize = 1001;
pub const ID_LANG_SINHALA: usize = 1002;
pub const ID_LANG_ENGLISH: usize = 1003;

pub const ID_PROV_BUILTIN: usize = 1009;
pub const ID_PROV_GROQ: usize = 1010;
pub const ID_PROV_GEMINI: usize = 1011;
pub const ID_PROV_CUSTOM: usize = 1012;

pub const ID_SETTINGS: usize = 1020;
pub const ID_AUTOSTART: usize = 1021;
pub const ID_QUIT: usize = 1029;

pub const ID_HISTORY_BASE: usize = 2000;

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

pub struct TrayIcon {
    hwnd: HWND,
    hicon: HICON,
}

impl TrayIcon {
    pub fn create(hwnd: HWND, cfg: &AppConfig) -> Result<Self, String> {
        let hinstance = unsafe { GetModuleHandleW(std::ptr::null()) };
        // Resource ID 1 is embedded by winresource in build.rs
        let hicon = unsafe {
            LoadImageW(
                hinstance,
                1usize as *const u16,
                IMAGE_ICON,
                16,
                16,
                LR_DEFAULTSIZE,
            ) as HICON
        };

        let mut nid: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = hwnd;
        nid.uID = 1;
        nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        nid.uCallbackMessage = WM_APP_TRAY;
        nid.hIcon = hicon;

        let tip = format!(
            "Svara — {} · Hold {}",
            cfg.language.short_label(),
            cfg.hotkey.display_name()
        );
        write_tip(&mut nid.szTip, &tip);

        let ok = unsafe { Shell_NotifyIconW(NIM_ADD, &nid) };
        if ok == 0 {
            return Err("Shell_NotifyIconW(NIM_ADD) failed".to_string());
        }

        Ok(Self { hwnd, hicon })
    }

    pub fn update_tooltip(&self, cfg: &AppConfig, status: &str) {
        let mut nid: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = self.hwnd;
        nid.uID = 1;
        nid.uFlags = NIF_TIP;
        let tip = format!(
            "Svara ({status}) — {} · {}",
            cfg.language.short_label(),
            cfg.hotkey.display_name()
        );
        write_tip(&mut nid.szTip, &tip);
        unsafe {
            Shell_NotifyIconW(NIM_MODIFY, &nid);
        }
    }

    pub fn show_context_menu(&self, cfg: &AppConfig, history: &[String]) {
        unsafe {
            let hmenu = CreatePopupMenu();
            if hmenu.is_null() {
                return;
            }

            let header = format!(
                "Svara v1.2  •  Hold {}",
                cfg.hotkey.display_name().replace(" (Recommended)", "")
            );
            AppendMenuW(hmenu, MF_STRING | MF_GRAYED, 0, to_wide(&header).as_ptr());
            AppendMenuW(hmenu, MF_SEPARATOR, 0, std::ptr::null());

            // Language quick-switch
            AppendMenuW(
                hmenu,
                MF_STRING | if cfg.language == Language::Auto { MF_CHECKED } else { 0 },
                ID_LANG_AUTO,
                to_wide("Auto-Detect (Sinhala + English)").as_ptr(),
            );
            AppendMenuW(
                hmenu,
                MF_STRING | if cfg.language == Language::Sinhala { MF_CHECKED } else { 0 },
                ID_LANG_SINHALA,
                to_wide("සිංහල (Sinhala)").as_ptr(),
            );
            AppendMenuW(
                hmenu,
                MF_STRING | if cfg.language == Language::English { MF_CHECKED } else { 0 },
                ID_LANG_ENGLISH,
                to_wide("English").as_ptr(),
            );

            AppendMenuW(hmenu, MF_SEPARATOR, 0, std::ptr::null());

            // Engine submenu
            let prov_menu = CreatePopupMenu();
            AppendMenuW(
                prov_menu,
                MF_STRING | if cfg.provider == Provider::BuiltInFree { MF_CHECKED } else { 0 },
                ID_PROV_BUILTIN,
                to_wide("Built-in Free AI (No API Key · Offline)").as_ptr(),
            );
            AppendMenuW(
                prov_menu,
                MF_STRING | if cfg.provider == Provider::Groq { MF_CHECKED } else { 0 },
                ID_PROV_GROQ,
                to_wide("Groq Whisper (Free API Key · Ultra-Fast)").as_ptr(),
            );
            AppendMenuW(
                prov_menu,
                MF_STRING | if cfg.provider == Provider::Gemini { MF_CHECKED } else { 0 },
                ID_PROV_GEMINI,
                to_wide("Google Gemini (Free API Key · Best Sinhala)").as_ptr(),
            );
            AppendMenuW(
                prov_menu,
                MF_STRING | if cfg.provider == Provider::CustomOpenAi { MF_CHECKED } else { 0 },
                ID_PROV_CUSTOM,
                to_wide("Custom Endpoint (Local / OpenAI)").as_ptr(),
            );
            AppendMenuW(
                hmenu,
                MF_POPUP,
                prov_menu as usize,
                to_wide("Speech Engine").as_ptr(),
            );

            // Recent transcriptions submenu
            let hist_menu = CreatePopupMenu();
            if history.is_empty() {
                AppendMenuW(
                    hist_menu,
                    MF_STRING | MF_GRAYED,
                    0,
                    to_wide("(No transcriptions yet)").as_ptr(),
                );
            } else {
                for (i, item) in history.iter().take(10).enumerate() {
                    let preview = truncate_menu_item(item, 48);
                    AppendMenuW(
                        hist_menu,
                        MF_STRING,
                        ID_HISTORY_BASE + i,
                        to_wide(&preview).as_ptr(),
                    );
                }
            }
            AppendMenuW(
                hmenu,
                MF_POPUP,
                hist_menu as usize,
                to_wide("Recent Transcriptions (Click to Copy)").as_ptr(),
            );

            AppendMenuW(hmenu, MF_SEPARATOR, 0, std::ptr::null());

            AppendMenuW(
                hmenu,
                MF_STRING | if cfg.auto_start { MF_CHECKED } else { 0 },
                ID_AUTOSTART,
                to_wide("Start with Windows").as_ptr(),
            );
            AppendMenuW(
                hmenu,
                MF_STRING,
                ID_SETTINGS,
                to_wide("Settings...").as_ptr(),
            );

            AppendMenuW(hmenu, MF_SEPARATOR, 0, std::ptr::null());

            AppendMenuW(hmenu, MF_STRING, ID_QUIT, to_wide("Quit Svara").as_ptr());

            let mut pt: POINT = std::mem::zeroed();
            GetCursorPos(&mut pt);
            SetForegroundWindow(self.hwnd);
            TrackPopupMenu(
                hmenu,
                TPM_LEFTALIGN | TPM_BOTTOMALIGN,
                pt.x,
                pt.y,
                0,
                self.hwnd,
                std::ptr::null(),
            );
            PostMessageW(self.hwnd, WM_NULL, 0, 0);
            DestroyMenu(hmenu);
        }
    }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        let mut nid: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = self.hwnd;
        nid.uID = 1;
        unsafe {
            Shell_NotifyIconW(NIM_DELETE, &nid);
            if !self.hicon.is_null() {
                DestroyIcon(self.hicon);
            }
        }
    }
}

fn write_tip(dest: &mut [u16; 128], text: &str) {
    let wide = to_wide(text);
    let len = wide.len().min(127);
    dest[..len].copy_from_slice(&wide[..len]);
    dest[len] = 0;
}

fn truncate_menu_item(s: &str, max_chars: usize) -> String {
    let clean = s.replace(['\r', '\n'], " ");
    let mut chars = clean.chars();
    let taken: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{taken}…")
    } else {
        taken
    }
}
