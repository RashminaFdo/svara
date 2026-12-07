use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Provider {
    Groq,
    Gemini,
    Deepgram,
    CustomOpenAi,
}

impl Provider {
    pub fn short_name(self) -> &'static str {
        match self {
            Provider::Groq => "Groq",
            Provider::Gemini => "Gemini",
            Provider::Deepgram => "Deepgram",
            Provider::CustomOpenAi => "Custom",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Provider::Groq => "Groq Whisper (Free · ~300ms)",
            Provider::Gemini => "Google Gemini (Free · Best Sinhala)",
            Provider::Deepgram => "Deepgram Nova ($200 Free · ~300ms)",
            Provider::CustomOpenAi => "Custom OpenAI-Compatible",
        }
    }

    pub fn from_index(idx: usize) -> Self {
        match idx {
            0 => Provider::Groq,
            1 => Provider::Gemini,
            2 => Provider::Deepgram,
            _ => Provider::CustomOpenAi,
        }
    }

    pub fn to_index(self) -> usize {
        match self {
            Provider::Groq => 0,
            Provider::Gemini => 1,
            Provider::Deepgram => 2,
            Provider::CustomOpenAi => 3,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Language {
    Auto,
    Sinhala,
    English,
}

impl Language {
    pub fn short_label(self) -> &'static str {
        match self {
            Language::Auto => "Auto · SI/EN",
            Language::Sinhala => "සිංහල",
            Language::English => "English",
        }
    }

    pub fn from_index(idx: usize) -> Self {
        match idx {
            0 => Language::Auto,
            1 => Language::Sinhala,
            _ => Language::English,
        }
    }

    pub fn to_index(self) -> usize {
        match self {
            Language::Auto => 0,
            Language::Sinhala => 1,
            Language::English => 2,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HotkeyPreset {
    RightAlt,
    RightCtrl,
    CtrlSpace,
    AltSpace,
    F9,
    CapsLock,
}

impl HotkeyPreset {
    pub fn display_name(self) -> &'static str {
        match self {
            HotkeyPreset::RightAlt => "Right Alt",
            HotkeyPreset::RightCtrl => "Right Ctrl",
            HotkeyPreset::CtrlSpace => "Ctrl + Space",
            HotkeyPreset::AltSpace => "Alt + Space",
            HotkeyPreset::F9 => "F9",
            HotkeyPreset::CapsLock => "Caps Lock",
        }
    }

    pub fn from_index(idx: usize) -> Self {
        match idx {
            0 => HotkeyPreset::RightAlt,
            1 => HotkeyPreset::RightCtrl,
            2 => HotkeyPreset::CtrlSpace,
            3 => HotkeyPreset::AltSpace,
            4 => HotkeyPreset::F9,
            _ => HotkeyPreset::CapsLock,
        }
    }

    pub fn to_index(self) -> usize {
        match self {
            HotkeyPreset::RightAlt => 0,
            HotkeyPreset::RightCtrl => 1,
            HotkeyPreset::CtrlSpace => 2,
            HotkeyPreset::AltSpace => 3,
            HotkeyPreset::F9 => 4,
            HotkeyPreset::CapsLock => 5,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub provider: Provider,
    pub groq_api_key: String,
    pub groq_model: String,
    pub gemini_api_key: String,
    pub gemini_model: String,
    pub deepgram_api_key: String,
    pub deepgram_model: String,
    pub custom_endpoint: String,
    pub custom_api_key: String,
    pub custom_model: String,
    pub language: Language,
    pub hotkey: HotkeyPreset,
    pub auto_start: bool,
    pub show_overlay: bool,
    pub play_chime: bool,
    pub restore_clipboard: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            provider: Provider::Gemini,
            groq_api_key: String::new(),
            groq_model: "whisper-large-v3-turbo".to_string(),
            gemini_api_key: String::new(),
            gemini_model: "gemini-2.5-flash".to_string(),
            deepgram_api_key: String::new(),
            deepgram_model: "nova-2".to_string(),
            custom_endpoint: "https://api.openai.com/v1/audio/transcriptions".to_string(),
            custom_api_key: String::new(),
            custom_model: "whisper-1".to_string(),
            language: Language::Auto,
            hotkey: HotkeyPreset::RightAlt,
            auto_start: false,
            show_overlay: true,
            play_chime: true,
            restore_clipboard: true,
        }
    }
}

impl AppConfig {
    pub fn config_path() -> PathBuf {
        let base = std::env::var("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("."));
        base.join("Svara").join("config.json")
    }

    pub fn load() -> Self {
        let path = Self::config_path();
        if let Ok(data) = fs::read_to_string(&path) {
            if let Ok(cfg) = serde_json::from_str::<AppConfig>(&data) {
                return cfg;
            }
        }
        Self::default()
    }

    pub fn save(&self) -> Result<(), String> {
        let path = Self::config_path();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("Failed to create config dir: {e}"))?;
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| format!("Failed to serialize config: {e}"))?;
        fs::write(&path, json).map_err(|e| format!("Failed to write config: {e}"))?;
        Ok(())
    }

    pub fn has_active_credentials(&self) -> bool {
        match self.provider {
            Provider::Groq => !self.groq_api_key.trim().is_empty(),
            Provider::Gemini => !self.gemini_api_key.trim().is_empty(),
            Provider::Deepgram => !self.deepgram_api_key.trim().is_empty(),
            Provider::CustomOpenAi => !self.custom_endpoint.trim().is_empty(),
        }
    }
}
