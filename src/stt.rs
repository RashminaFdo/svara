use crate::config::{AppConfig, Language, Provider};
use crate::offline;
use base64::Engine;
use serde::Deserialize;
use std::time::Duration;

#[derive(Deserialize)]
struct WhisperResponse {
    text: String,
}

#[derive(Deserialize)]
struct GeminiResponse {
    candidates: Option<Vec<GeminiCandidate>>,
}

#[derive(Deserialize)]
struct GeminiCandidate {
    content: Option<GeminiContent>,
}

#[derive(Deserialize)]
struct GeminiContent {
    parts: Option<Vec<GeminiPart>>,
}

#[derive(Deserialize)]
struct GeminiPart {
    text: Option<String>,
}

pub fn transcribe<F>(cfg: &AppConfig, wav_bytes: &[u8], on_status: F) -> Result<String, String>
where
    F: FnMut(&str),
{
    match cfg.provider {
        Provider::BuiltInFree => offline::transcribe_offline(cfg, wav_bytes, on_status),
        Provider::Groq => transcribe_openai_compat(
            "https://api.groq.com/openai/v1/audio/transcriptions",
            cfg.groq_api_key.trim(),
            if cfg.groq_model.trim().is_empty() {
                "whisper-large-v3-turbo"
            } else {
                cfg.groq_model.trim()
            },
            cfg.language,
            wav_bytes,
            "Groq",
        ),
        Provider::Gemini => transcribe_gemini(
            cfg.gemini_api_key.trim(),
            if cfg.gemini_model.trim().is_empty() {
                "gemini-2.5-flash"
            } else {
                cfg.gemini_model.trim()
            },
            cfg.language,
            wav_bytes,
        ),
        Provider::CustomOpenAi => transcribe_openai_compat(
            cfg.custom_endpoint.trim(),
            cfg.custom_api_key.trim(),
            if cfg.custom_model.trim().is_empty() {
                "whisper-1"
            } else {
                cfg.custom_model.trim()
            },
            cfg.language,
            wav_bytes,
            "Custom endpoint",
        ),
    }
}

fn transcribe_openai_compat(
    url: &str,
    api_key: &str,
    model: &str,
    language: Language,
    wav_bytes: &[u8],
    provider_label: &str,
) -> Result<String, String> {
    if url.is_empty() {
        return Err(format!("{provider_label} URL is empty. Configure it in Settings."));
    }
    if provider_label == "Groq" && api_key.is_empty() {
        return Err("Groq API key not set. Open Settings for free key link.".to_string());
    }

    let boundary = "----SvaraBoundary9f8e7d6c5b4a";
    let mut body = Vec::with_capacity(wav_bytes.len() + 1024);

    body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    body.extend_from_slice(
        b"Content-Disposition: form-data; name=\"file\"; filename=\"audio.wav\"\r\n",
    );
    body.extend_from_slice(b"Content-Type: audio/wav\r\n\r\n");
    body.extend_from_slice(wav_bytes);
    body.extend_from_slice(b"\r\n");

    append_form_field(&mut body, boundary, "model", model);
    append_form_field(&mut body, boundary, "response_format", "json");
    append_form_field(&mut body, boundary, "temperature", "0");

    match language {
        Language::Sinhala => {
            append_form_field(&mut body, boundary, "language", "si");
            append_form_field(
                &mut body,
                boundary,
                "prompt",
                "සිංහල භාෂාවෙන් නිවැරදිව ලියන්න.",
            );
        }
        Language::English => {
            append_form_field(&mut body, boundary, "language", "en");
        }
        Language::Auto => {
            append_form_field(
                &mut body,
                boundary,
                "prompt",
                "Transcribe accurately in Sinhala (සිංහල) and English.",
            );
        }
    }

    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());

    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(8))
        .timeout_read(Duration::from_secs(25))
        .build();

    let mut req = agent
        .post(url)
        .set(
            "Content-Type",
            &format!("multipart/form-data; boundary={boundary}"),
        );
    if !api_key.is_empty() {
        req = req.set("Authorization", &format!("Bearer {api_key}"));
    }

    let resp = req.send_bytes(&body).map_err(|e| match e {
        ureq::Error::Status(code, r) => {
            let msg = r.into_string().unwrap_or_default();
            if code == 401 {
                format!("{provider_label}: Invalid API key (401)")
            } else if code == 429 {
                format!("{provider_label}: Rate limit reached (429)")
            } else {
                format!("{provider_label} HTTP {code}: {}", truncate_err(&msg))
            }
        }
        ureq::Error::Transport(t) => format!("Network error: {t}"),
    })?;

    let parsed: WhisperResponse = resp
        .into_json()
        .map_err(|e| format!("Invalid response JSON: {e}"))?;

    Ok(clean_transcript(&parsed.text))
}

fn transcribe_gemini(
    api_key: &str,
    model: &str,
    language: Language,
    wav_bytes: &[u8],
) -> Result<String, String> {
    if api_key.is_empty() {
        return Err("Gemini API key not set. Open Settings for free key link.".to_string());
    }

    let url = format!(
        "https://generativelanguage.googleapis.com/v1beta/models/{model}:generateContent?key={api_key}"
    );

    let prompt = match language {
        Language::Sinhala => {
            "Transcribe this audio accurately in Sinhala Unicode script (සිංහල). Output ONLY the transcribed text with natural punctuation. No explanations, no quotes, no markdown. If there is no speech, output an empty string."
        }
        Language::English => {
            "Transcribe this audio accurately in English. Output ONLY the transcribed text with natural punctuation. No explanations, no quotes, no markdown. If there is no speech, output an empty string."
        }
        Language::Auto => {
            "Transcribe this audio accurately. The speaker may speak in Sinhala (සිංහල), English, or mix both (code-switching). Write Sinhala words in Sinhala Unicode script and English words in English. Output ONLY the transcribed text with natural punctuation. No explanations, no quotes, no markdown. If there is no speech, output an empty string."
        }
    };

    let b64 = base64::engine::general_purpose::STANDARD.encode(wav_bytes);
    let payload = serde_json::json!({
        "contents": [{
            "parts": [
                { "text": prompt },
                {
                    "inline_data": {
                        "mime_type": "audio/wav",
                        "data": b64
                    }
                }
            ]
        }],
        "generationConfig": {
            "temperature": 0.0
        }
    });

    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(8))
        .timeout_read(Duration::from_secs(25))
        .build();

    let resp = agent
        .post(&url)
        .set("Content-Type", "application/json")
        .send_json(payload)
        .map_err(|e| match e {
            ureq::Error::Status(code, r) => {
                let msg = r.into_string().unwrap_or_default();
                if code == 400 || code == 403 {
                    format!("Gemini API key error ({code})")
                } else if code == 429 {
                    "Gemini: Rate limit reached (429)".to_string()
                } else {
                    format!("Gemini HTTP {code}: {}", truncate_err(&msg))
                }
            }
            ureq::Error::Transport(t) => format!("Network error: {t}"),
        })?;

    let parsed: GeminiResponse = resp
        .into_json()
        .map_err(|e| format!("Invalid Gemini JSON: {e}"))?;

    let text = parsed
        .candidates
        .and_then(|c| c.into_iter().next())
        .and_then(|c| c.content)
        .and_then(|c| c.parts)
        .and_then(|p| p.into_iter().next())
        .and_then(|p| p.text)
        .unwrap_or_default();

    Ok(clean_transcript(&text))
}

fn append_form_field(buf: &mut Vec<u8>, boundary: &str, name: &str, value: &str) {
    buf.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    buf.extend_from_slice(
        format!("Content-Disposition: form-data; name=\"{name}\"\r\n\r\n").as_bytes(),
    );
    buf.extend_from_slice(value.as_bytes());
    buf.extend_from_slice(b"\r\n");
}

fn clean_transcript(s: &str) -> String {
    s.trim().to_string()
}

fn truncate_err(s: &str) -> String {
    let trimmed = s.trim();
    if trimmed.len() > 80 {
        format!("{}...", &trimmed[..80])
    } else {
        trimmed.to_string()
    }
}
