use crate::config::{AppConfig, Language, OfflineModel};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

const WHISPER_ZIP_URL: &str =
    "https://github.com/ggml-org/whisper.cpp/releases/download/v1.8.3/whisper-bin-x64.zip";

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;

pub fn offline_dir() -> PathBuf {
    let base = std::env::var("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."));
    base.join("Svara").join("offline")
}

pub fn whisper_cli_path() -> PathBuf {
    offline_dir().join("Release").join("whisper-cli.exe")
}

pub fn model_path(model: OfflineModel) -> PathBuf {
    offline_dir().join(model.filename())
}

pub fn is_ready(model: OfflineModel) -> bool {
    whisper_cli_path().exists() && model_path(model).exists()
}

/// Downloads the official MIT whisper.cpp CLI (~4 MB) and the chosen quantized model on first use.
/// Once cached in %APPDATA%\Svara\offline, works 100% offline with zero API keys and 0 MB idle RAM.
pub fn ensure_installed<F>(model: OfflineModel, mut on_status: F) -> Result<(), String>
where
    F: FnMut(&str),
{
    let dir = offline_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("Cannot create offline folder: {e}"))?;

    // 1. Download & extract whisper-cli.exe if missing
    if !whisper_cli_path().exists() {
        on_status("Setup AI (1/2)...");
        let zip_path = dir.join("whisper-bin-x64.zip");
        download_file(WHISPER_ZIP_URL, &zip_path, |pct| {
            on_status(&format!("Engine {pct}%"));
        })?;

        on_status("Extracting AI...");
        let status = Command::new("tar.exe")
            .args(["-xf", &zip_path.to_string_lossy(), "-C", &dir.to_string_lossy()])
            .creation_flags(CREATE_NO_WINDOW)
            .status()
            .map_err(|e| format!("Failed to extract whisper-cli: {e}"))?;

        let _ = fs::remove_file(&zip_path);
        if !status.success() || !whisper_cli_path().exists() {
            return Err("Could not extract offline AI engine".to_string());
        }
    }

    // 2. Download quantized Whisper model if missing
    let mpath = model_path(model);
    if !mpath.exists() {
        let tmp_path = dir.join(format!("{}.part", model.filename()));
        on_status("Model 0%");
        download_file(model.download_url(), &tmp_path, |pct| {
            on_status(&format!("Model {pct}%"));
        })?;
        fs::rename(&tmp_path, &mpath).map_err(|e| format!("Failed to save model file: {e}"))?;
    }

    Ok(())
}

/// Runs whisper-cli.exe on-demand with BELOW_NORMAL priority and capped CPU threads,
/// then exits immediately so 0 KB of AI model RAM remains resident when idle.
pub fn transcribe_offline<F>(
    cfg: &AppConfig,
    wav_bytes: &[u8],
    mut on_status: F,
) -> Result<String, String>
where
    F: FnMut(&str),
{
    ensure_installed(cfg.offline_model, &mut on_status)?;

    on_status("Thinking...");

    let wav_path = std::env::temp_dir().join("svara_clip.wav");
    fs::write(&wav_path, wav_bytes).map_err(|e| format!("Failed to write temp audio: {e}"))?;

    // Cap threads to half of CPU cores (between 2 and 4) so Android Studio stays silky smooth
    let cores = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);
    let threads = (cores / 2).clamp(2, 4).to_string();

    let lang_arg = match cfg.language {
        Language::Sinhala => "si",
        Language::English => "en",
        Language::Auto => "auto",
    };

    let mut cmd = Command::new(whisper_cli_path());
    cmd.args([
        "-m",
        &model_path(cfg.offline_model).to_string_lossy(),
        "-f",
        &wav_path.to_string_lossy(),
        "-l",
        lang_arg,
        "-t",
        &threads,
        "-nt", // no timestamps
        "-np", // no progress/debug noise
    ])
    .creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS);

    let output = cmd
        .output()
        .map_err(|e| format!("Offline AI failed to start: {e}"));

    let _ = fs::remove_file(&wav_path);

    let output = output?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let snippet = stderr.lines().last().unwrap_or("Offline AI error");
        return Err(format!("Offline AI error: {snippet}"));
    }

    let raw = String::from_utf8_lossy(&output.stdout);
    let cleaned = raw
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('[') && *l != "(silence)" && *l != "(blank audio)")
        .collect::<Vec<_>>()
        .join(" ");

    Ok(cleaned.trim().to_string())
}

fn download_file<F>(url: &str, dest: &Path, mut on_pct: F) -> Result<(), String>
where
    F: FnMut(u8),
{
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(15))
        .timeout_read(Duration::from_secs(120))
        .build();

    let resp = agent
        .get(url)
        .set("User-Agent", "Svara/1.2")
        .call()
        .map_err(|e| format!("Download failed: {e}"))?;

    let total_bytes: u64 = resp
        .header("Content-Length")
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);

    let mut reader = resp.into_reader();
    let mut file = File::create(dest).map_err(|e| format!("Cannot create file: {e}"))?;

    let mut buf = [0u8; 32 * 1024];
    let mut downloaded: u64 = 0;
    let mut last_pct: u8 = 255;

    loop {
        let n = reader
            .read(&mut buf)
            .map_err(|e| format!("Download interrupted: {e}"))?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n])
            .map_err(|e| format!("Disk write error: {e}"))?;
        downloaded += n as u64;

        if total_bytes > 0 {
            let pct = ((downloaded * 100) / total_bytes).min(100) as u8;
            if pct != last_pct && (pct == 100 || pct.saturating_sub(last_pct) >= 2 || last_pct == 255)
            {
                last_pct = pct;
                on_pct(pct);
            }
        }
    }

    Ok(())
}
