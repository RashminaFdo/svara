use crate::config::{AppConfig, Language, OfflineModel};
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

const WHISPER_ZIP_URL: &str =
    "https://github.com/ggml-org/whisper.cpp/releases/download/v1.8.3/whisper-bin-x64.zip";
const WHISPER_ZIP_BYTES: u64 = 3_968_674;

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

fn expected_model_bytes(model: OfflineModel) -> u64 {
    match model {
        OfflineModel::SmallQ5 => 190_085_487,
        OfflineModel::LargeTurboQ5 => 574_041_195,
        OfflineModel::BaseQ5 => 59_707_625,
    }
}

pub fn is_ready(model: OfflineModel) -> bool {
    whisper_cli_path().exists() && model_path(model).exists()
}

/// Downloads the official MIT whisper.cpp CLI (~4 MB) and the chosen quantized model on first use
/// using Windows' built-in curl.exe (Schannel TLS + full redirect/retry support) and tar.exe.
pub fn ensure_installed<F>(model: OfflineModel, mut on_status: F) -> Result<(), String>
where
    F: FnMut(&str),
{
    let dir = offline_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("Cannot create offline folder: {e}"))?;

    // 1. Download & extract whisper-cli.exe if missing
    if !whisper_cli_path().exists() {
        on_status("Engine 0%");
        let zip_path = dir.join("whisper-bin-x64.zip");
        let _ = fs::remove_file(&zip_path);
        download_with_curl(WHISPER_ZIP_URL, &zip_path, WHISPER_ZIP_BYTES, |pct| {
            on_status(&format!("Engine {pct}%"));
        })?;

        on_status("Extracting AI...");
        let status = Command::new("tar.exe")
            .args([
                "-xf",
                &zip_path.to_string_lossy(),
                "-C",
                &dir.to_string_lossy(),
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .status()
            .map_err(|e| format!("Failed to extract AI: {e}"))?;

        let _ = fs::remove_file(&zip_path);
        if !status.success() || !whisper_cli_path().exists() {
            return Err("Could not extract offline AI engine".to_string());
        }
    }

    // 2. Download quantized Whisper model if missing
    let mpath = model_path(model);
    if !mpath.exists() {
        let tmp_path = dir.join(format!("{}.part", model.filename()));
        let _ = fs::remove_file(&tmp_path);
        on_status("Model 0%");
        download_with_curl(
            model.download_url(),
            &tmp_path,
            expected_model_bytes(model),
            |pct| {
                on_status(&format!("Model {pct}%"));
            },
        )?;
        fs::rename(&tmp_path, &mpath).map_err(|e| format!("Failed to save model: {e}"))?;
    }

    Ok(())
}

/// Runs whisper-cli.exe on-demand with BELOW_NORMAL priority and capped CPU threads,
/// writes lossless UTF-8 output via `-otxt`, then exits immediately (0 MB idle RAM).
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

    let tmp_dir = std::env::temp_dir();
    let wav_path = tmp_dir.join("svara_clip.wav");
    let out_prefix = tmp_dir.join("svara_clip_out");
    let out_txt = tmp_dir.join("svara_clip_out.txt");

    let _ = fs::remove_file(&out_txt);
    fs::write(&wav_path, wav_bytes).map_err(|e| format!("Failed to write temp audio: {e}"))?;

    // Cap threads to half of CPU cores (between 2 and 4) so Android Studio stays smooth
    let cores = thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);
    let threads = (cores / 2).clamp(2, 4).to_string();

    let lang_arg = match cfg.language {
        Language::Sinhala => "si",
        Language::English => "en",
        Language::Auto => "auto",
    };

    let cli_path = whisper_cli_path();
    let cli_dir = cli_path.parent().unwrap_or_else(|| Path::new("."));

    let mut cmd = Command::new(&cli_path);
    cmd.current_dir(cli_dir)
        .args([
            "-m",
            &model_path(cfg.offline_model).to_string_lossy(),
            "-f",
            &wav_path.to_string_lossy(),
            "-l",
            lang_arg,
            "-t",
            &threads,
            "-nt",
            "-np",
            "-otxt",
            "-of",
            &out_prefix.to_string_lossy(),
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS);

    let output = cmd
        .output()
        .map_err(|e| format!("Offline AI failed to start: {e}"));

    let _ = fs::remove_file(&wav_path);

    let output = output?;
    let file_text = fs::read_to_string(&out_txt).ok();
    let _ = fs::remove_file(&out_txt);

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let snippet = stderr
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("Offline AI failed");
        return Err(format!("Offline AI: {snippet}"));
    }

    let raw = file_text.unwrap_or_else(|| String::from_utf8_lossy(&output.stdout).into_owned());
    let cleaned = raw
        .lines()
        .map(str::trim)
        .filter(|l| {
            !l.is_empty()
                && !l.starts_with('[')
                && !l.eq_ignore_ascii_case("(silence)")
                && !l.eq_ignore_ascii_case("(blank audio)")
                && !l.eq_ignore_ascii_case("[BLANK_AUDIO]")
        })
        .collect::<Vec<_>>()
        .join(" ");

    Ok(cleaned.trim().to_string())
}

fn download_with_curl<F>(
    url: &str,
    dest: &Path,
    expected_bytes: u64,
    mut on_pct: F,
) -> Result<(), String>
where
    F: FnMut(u8),
{
    let mut child = Command::new("curl.exe")
        .args([
            "-fL",
            "--retry",
            "3",
            "--retry-delay",
            "1",
            "--connect-timeout",
            "15",
            "-sS",
            "-o",
            &dest.to_string_lossy(),
            url,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("Could not run curl.exe: {e}"))?;

    let mut last_pct: u8 = 255;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if status.success() && dest.exists() {
                    on_pct(100);
                    return Ok(());
                } else {
                    let _ = fs::remove_file(dest);
                    return Err("Download failed — check internet".to_string());
                }
            }
            Ok(None) => {
                if expected_bytes > 0 {
                    if let Ok(meta) = fs::metadata(dest) {
                        let pct = ((meta.len() * 100) / expected_bytes).min(99) as u8;
                        if pct != last_pct {
                            last_pct = pct;
                            on_pct(pct);
                        }
                    }
                }
                thread::sleep(Duration::from_millis(200));
            }
            Err(e) => {
                let _ = child.kill();
                let _ = fs::remove_file(dest);
                return Err(format!("Download error: {e}"));
            }
        }
    }
}
