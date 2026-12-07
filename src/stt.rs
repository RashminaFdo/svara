use crate::config::{AppConfig, Language, Provider};
use base64::Engine;
use serde::Deserialize;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

// Persistent HTTP agent with Windows Schannel TLS + keep-alive -> eliminates ~250ms handshake per dictation!
static HTTP_AGENT: OnceLock<ureq::Agent> = OnceLock::new();

fn agent() -> &'static ureq::Agent {
    HTTP_AGENT.get_or_init(|| {
        let mut builder = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(8))
            .timeout_read(Duration::from_secs(20));
        if let Ok(tls) = native_tls::TlsConnector::new() {
            builder = builder.tls_connector(Arc::new(tls));
        }
        builder.build()
    })
}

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

#[derive(Deserialize)]
struct DeepgramResponse {
    results: Option<DeepgramResults>,
}

#[derive(Deserialize)]
struct DeepgramResults {
    channels: Option<Vec<DeepgramChannel>>,
}

#[derive(Deserialize)]
struct DeepgramChannel {
    alternatives: Option<Vec<DeepgramAlt>>,
}

#[derive(Deserialize)]
struct DeepgramAlt {
    transcript: Option<String>,
}

pub fn transcribe(cfg: &AppConfig, wav_bytes: &[u8]) -> Result<String, String> {
    match cfg.provider {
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
        Provider::Deepgram => transcribe_deepgram(
            cfg.deepgram_api_key.trim(),
            if cfg.deepgram_model.trim().is_empty() {
                "nova-2"
            } else {
                cfg.deepgram_model.trim()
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
            "Custom",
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
        return Err(format!("{provider_label} URL is empty"));
    }
    if provider_label == "Groq" && api_key.is_empty() {
        return Err("Set Groq API key in Settings".to_string());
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
                "සිංහල භාෂාවෙන් නිවැරදිව සිංහල අකුරෙන් ලියන්න.",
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
                "The speaker is speaking Sinhala (සිංහල) or English. Transcribe Sinhala in Sinhala script, never Tamil.",
            );
        }
    }

    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());

    let mut req = agent()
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
                format!("{provider_label}: Invalid API key")
            } else if code == 429 {
                format!("{provider_label}: Rate limit (429)")
            } else {
                format!("{provider_label} HTTP {code}: {}", truncate_err(&msg))
            }
        }
        ureq::Error::Transport(_) => "Network error — check internet".to_string(),
    })?;

    let parsed: WhisperResponse = resp
        .into_json()
        .map_err(|e| format!("Invalid JSON: {e}"))?;

    Ok(parsed.text.trim().to_string())
}

fn transcribe_gemini(
    api_key: &str,
    model: &str,
    language: Language,
    wav_bytes: &[u8],
) -> Result<String, String> {
    if api_key.is_empty() {
        return Err("Set Gemini API key in Settings".to_string());
    }

    let url = format!(
        "https://generativelanguage.googleapis.com/v1beta/models/{model}:generateContent?key={api_key}"
    );

    let prompt = match language {
        Language::Sinhala => {
            "Transcribe this spoken audio accurately in Sinhala Unicode script (සිංහල). Never use Tamil script. Output ONLY the exact transcribed text with natural punctuation. No explanations, no quotes, no markdown. If silent, output empty string."
        }
        Language::English => {
            "Transcribe this spoken audio accurately in English. Output ONLY the exact transcribed text with natural punctuation. No explanations, no quotes, no markdown. If silent, output empty string."
        }
        Language::Auto => {
            "Transcribe this spoken audio accurately. The speaker speaks Sinhala (සිංහල), English, or mixes both (Singlish/code-switching). Write Sinhala words in Sinhala Unicode script (never Tamil) and English words in English. Output ONLY the transcribed text with natural punctuation. No explanations or quotes."
        }
    };

    let b64 = base64::engine::general_purpose::STANDARD.encode(wav_bytes);
    // thinkingBudget: 0 makes gemini-2.5-flash respond in ~400-700ms instead of 2-3 seconds!
    let mut gen_cfg = serde_json::json!({
        "temperature": 0.0
    });
    if model.contains("2.5") {
        gen_cfg["thinkingConfig"] = serde_json::json!({ "thinkingBudget": 0 });
    }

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
        "generationConfig": gen_cfg
    });

    let resp = agent()
        .post(&url)
        .set("Content-Type", "application/json")
        .send_json(payload)
        .map_err(|e| match e {
            ureq::Error::Status(code, r) => {
                let msg = r.into_string().unwrap_or_default();
                if code == 400 || code == 403 {
                    "Gemini: Invalid API key".to_string()
                } else if code == 429 {
                    "Gemini: Rate limit (429)".to_string()
                } else {
                    format!("Gemini HTTP {code}: {}", truncate_err(&msg))
                }
            }
            ureq::Error::Transport(_) => "Network error — check internet".to_string(),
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

    Ok(text.trim().to_string())
}

fn transcribe_deepgram(
    api_key: &str,
    model: &str,
    language: Language,
    wav_bytes: &[u8],
) -> Result<String, String> {
    if api_key.is_empty() {
        return Err("Set Deepgram API key in Settings".to_string());
    }

    let lang_param = match language {
        Language::Sinhala => "language=si",
        Language::English => "language=en",
        Language::Auto => "detect_language=true",
    };
    let url = format!(
        "https://api.deepgram.com/v1/listen?model={model}&smart_format=true&{lang_param}"
    );

    let resp = agent()
        .post(&url)
        .set("Authorization", &format!("Token {api_key}"))
        .set("Content-Type", "audio/wav")
        .send_bytes(wav_bytes)
        .map_err(|e| match e {
            ureq::Error::Status(code, r) => {
                let msg = r.into_string().unwrap_or_default();
                if code == 401 {
                    "Deepgram: Invalid API key".to_string()
                } else if code == 429 {
                    "Deepgram: Rate limit (429)".to_string()
                } else {
                    format!("Deepgram HTTP {code}: {}", truncate_err(&msg))
                }
            }
            ureq::Error::Transport(_) => "Network error — check internet".to_string(),
        })?;

    let parsed: DeepgramResponse = resp
        .into_json()
        .map_err(|e| format!("Invalid Deepgram JSON: {e}"))?;

    let text = parsed
        .results
        .and_then(|r| r.channels)
        .and_then(|c| c.into_iter().next())
        .and_then(|c| c.alternatives)
        .and_then(|a| a.into_iter().next())
        .and_then(|a| a.transcript)
        .unwrap_or_default();

    Ok(text.trim().to_string())
}

fn append_form_field(buf: &mut Vec<u8>, boundary: &str, name: &str, value: &str) {
    buf.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    buf.extend_from_slice(
        format!("Content-Disposition: form-data; name=\"{name}\"\r\n\r\n").as_bytes(),
    );
    buf.extend_from_slice(value.as_bytes());
    buf.extend_from_slice(b"\r\n");
}

fn truncate_err(s: &str) -> String {
    let trimmed = s.trim();
    if trimmed.len() > 48 {
        format!("{}...", &trimmed[..48])
    } else {
        trimmed.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn https_tls_connects_to_groq_and_gemini() {
        // Expect HTTP 401/400/403 (proving TLS handshake succeeded, NOT Transport error)
        let groq = agent().get("https://api.groq.com/openai/v1/models").call();
        match groq {
            Err(ureq::Error::Status(code, _)) => assert!(code == 401 || code == 403),
            Ok(_) => {}
            Err(ureq::Error::Transport(t)) => panic!("Groq TLS transport failed: {t}"),
        }

        let gem = agent()
            .get("https://generativelanguage.googleapis.com/v1beta/models")
            .call();
        match gem {
            Err(ureq::Error::Status(code, _)) => assert!(code == 400 || code == 403 || code == 401),
            Ok(_) => {}
            Err(ureq::Error::Transport(t)) => panic!("Gemini TLS transport failed: {t}"),
        }
    }
}
