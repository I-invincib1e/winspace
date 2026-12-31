//! WinHTTP OpenAI-compatible & Gemini REST provider adapters (Agent 4).
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::fmt::Write as _;

use windows::Win32::Networking::WinHttp::{
    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_ADDREQ_FLAG_ADD, WINHTTP_ADDREQ_FLAG_REPLACE,
    WINHTTP_FLAG_SECURE, WINHTTP_OPEN_REQUEST_FLAGS, WINHTTP_QUERY_FLAG_NUMBER,
    WINHTTP_QUERY_STATUS_CODE, WinHttpAddRequestHeaders, WinHttpCloseHandle, WinHttpConnect,
    WinHttpOpen, WinHttpOpenRequest, WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse,
    WinHttpSendRequest, WinHttpSetTimeouts,
};
use windows::core::{Error as WinError, HSTRING, PCWSTR, w};

use super::json::Value;
use super::{
    ActionPlan, AssistantConfig, AssistantContext, AudioClip, DesktopAction, MAX_UI_NODES,
    ProviderKind, ProviderReply,
};

const MAX_RESPONSE_BYTES: usize = 4 * 1024 * 1024;
const STT_BOUNDARY: &str = "----InvIslandBoundary9f3c7a2e4b8d1056";
const SYSTEM_PROMPT: &str = "You are a desktop assistant. Respond ONLY with JSON {\"answer\":\"...\",\"plan\":{\"summary\":\"...\",\"steps\":[...]}} or {\"answer\":\"...\",\"plan\":null}. Step types: click(x,y), double_click(x,y), scroll(x,y,delta_y), type_text(text), shortcut(keys), wait_ms(ms). Max 8 steps.";

/// Encodes binary payloads (JPEG screenshots, WAV audio) as standard Base64.
pub fn base64_encode(bytes: &[u8]) -> String {
    const TBL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let (b0, b1, b2) = (
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        );
        let n = (u32::from(b0) << 16) | (u32::from(b1) << 8) | u32::from(b2);
        out.push(TBL[((n >> 18) & 0x3f) as usize] as char);
        out.push(TBL[((n >> 12) & 0x3f) as usize] as char);
        out.push(if chunk.len() > 1 {
            TBL[((n >> 6) & 0x3f) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TBL[(n & 0x3f) as usize] as char
        } else {
            '='
        });
    }
    out
}

/// Builds an OpenAI-compatible `/chat/completions` JSON payload with redacted UI nodes and optional JPEG.
pub fn build_openai_chat_request(cfg: &AssistantConfig, ctx: &AssistantContext) -> String {
    let text = build_context_text(ctx);
    let user_content = match &ctx.screen {
        Some(f) if !f.jpeg_bytes.is_empty() => Value::Array(vec![
            obj([
                ("type", Value::String("text".into())),
                ("text", Value::String(text)),
            ]),
            obj([
                ("type", Value::String("image_url".into())),
                (
                    "image_url",
                    obj([(
                        "url",
                        Value::String(format!(
                            "data:image/jpeg;base64,{}",
                            base64_encode(&f.jpeg_bytes)
                        )),
                    )]),
                ),
            ]),
        ]),
        _ => Value::String(text),
    };
    obj([
        ("model", Value::String(cfg.model.clone())),
        ("temperature", Value::Number(0.2)),
        (
            "messages",
            Value::Array(vec![
                obj([
                    ("role", Value::String("system".into())),
                    ("content", Value::String(SYSTEM_PROMPT.into())),
                ]),
                obj([
                    ("role", Value::String("user".into())),
                    ("content", user_content),
                ]),
            ]),
        ),
    ])
    .to_json_string()
}

/// Parses an OpenAI `/chat/completions` JSON response into `ProviderReply`.
pub fn parse_openai_chat_response(body: &str) -> Result<ProviderReply, String> {
    let root = Value::parse(body)?;
    if let Some(msg) = root
        .get("error")
        .and_then(|e| e.get("message"))
        .and_then(Value::as_str)
    {
        return Err(format!("provider error: {msg}"));
    }
    let content = root
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|a| a.first())
        .and_then(|c| c.get("message"))
        .and_then(|m| m.get("content"))
        .ok_or_else(|| "missing choices[0].message.content".to_string())?;
    let text = match content {
        Value::String(s) => s.clone(),
        Value::Array(parts) => parts
            .iter()
            .filter_map(|p| p.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join("\n"),
        _ => return Err("unexpected OpenAI message content type".into()),
    };
    extract_reply_from_text(&text)
}

/// Builds a Gemini `/models/{model}:generateContent` JSON payload with optional `inlineData` JPEG.
pub fn build_gemini_request(ctx: &AssistantContext) -> String {
    let mut parts = vec![obj([("text", Value::String(build_context_text(ctx)))])];
    if let Some(f) = &ctx.screen
        && !f.jpeg_bytes.is_empty()
    {
        parts.push(obj([(
            "inlineData",
            obj([
                ("mimeType", Value::String("image/jpeg".into())),
                ("data", Value::String(base64_encode(&f.jpeg_bytes))),
            ]),
        )]));
    }
    obj([
        (
            "systemInstruction",
            obj([(
                "parts",
                Value::Array(vec![obj([("text", Value::String(SYSTEM_PROMPT.into()))])]),
            )]),
        ),
        (
            "contents",
            Value::Array(vec![obj([
                ("role", Value::String("user".into())),
                ("parts", Value::Array(parts)),
            ])]),
        ),
        (
            "generationConfig",
            obj([
                ("temperature", Value::Number(0.2)),
                ("responseMimeType", Value::String("application/json".into())),
            ]),
        ),
    ])
    .to_json_string()
}

/// Parses a Gemini `generateContent` JSON response into `ProviderReply`.
pub fn parse_gemini_response(body: &str) -> Result<ProviderReply, String> {
    extract_reply_from_text(&extract_gemini_text(body)?)
}

/// Builds a multipart/form-data WAV body and `Content-Type` header for OpenAI `/audio/transcriptions`.
pub fn build_openai_multipart_stt(model: &str, wav_bytes: &[u8]) -> (String, Vec<u8>) {
    let mut body = Vec::with_capacity(wav_bytes.len() + 256);
    for s in [
        "--",
        STT_BOUNDARY,
        "\r\nContent-Disposition: form-data; name=\"model\"\r\n\r\n",
        model,
        "\r\n--",
        STT_BOUNDARY,
        "\r\nContent-Disposition: form-data; name=\"file\"; filename=\"speech.wav\"\r\nContent-Type: audio/wav\r\n\r\n",
    ] {
        body.extend_from_slice(s.as_bytes());
    }
    body.extend_from_slice(wav_bytes);
    for s in ["\r\n--", STT_BOUNDARY, "--\r\n"] {
        body.extend_from_slice(s.as_bytes());
    }
    (
        format!("multipart/form-data; boundary={STT_BOUNDARY}"),
        body,
    )
}

/// Transcribes a recorded WAV clip via OpenAI `/audio/transcriptions` or Gemini `audio/wav`.
pub fn transcribe_audio(cfg: &AssistantConfig, clip: &AudioClip) -> Result<String, String> {
    if clip.wav_bytes.is_empty() {
        return Err("audio clip is empty".into());
    }
    let ep = parse_base_url(&cfg.base_url)?;
    let api_key = resolve_api_key(cfg, ep.host)?;
    match cfg.provider {
        ProviderKind::OpenAiCompat => {
            let model = if cfg.model.contains("whisper") || cfg.model.contains("transcribe") {
                cfg.model.trim()
            } else {
                "whisper-1"
            };
            let (ct, body) = build_openai_multipart_stt(model, &clip.wav_bytes);
            let raw = post_with_auth(
                cfg.provider,
                &ep,
                &format!("{}/audio/transcriptions", ep.base_path),
                &ct,
                &body,
                api_key,
            )?;
            Value::parse(&raw)?
                .get("text")
                .and_then(Value::as_str)
                .map(|s| s.trim().to_string())
                .ok_or_else(|| "missing transcription 'text' field".into())
        }
        ProviderKind::Gemini => {
            let model = valid_model_name(&cfg.model)?;
            let body = obj([(
                "contents",
                Value::Array(vec![obj([
                    ("role", Value::String("user".into())),
                    (
                        "parts",
                        Value::Array(vec![
                            obj([(
                                "text",
                                Value::String(
                                    "Transcribe this audio verbatim. Output only spoken text."
                                        .into(),
                                ),
                            )]),
                            obj([(
                                "inlineData",
                                obj([
                                    ("mimeType", Value::String("audio/wav".into())),
                                    ("data", Value::String(base64_encode(&clip.wav_bytes))),
                                ]),
                            )]),
                        ]),
                    ),
                ])]),
            )])
            .to_json_string();
            let raw = post_with_auth(
                cfg.provider,
                &ep,
                &format!("{}/models/{model}:generateContent", ep.base_path),
                "application/json",
                body.as_bytes(),
                api_key,
            )?;
            Ok(extract_gemini_text(&raw)?.trim().to_string())
        }
    }
}

/// Sends one multimodal turn to the configured OpenAI-compatible or Gemini endpoint via WinHTTP.
pub fn complete_turn(
    cfg: &AssistantConfig,
    ctx: &AssistantContext,
) -> Result<ProviderReply, String> {
    if ctx.prompt.trim().is_empty() && ctx.screen.is_none() {
        return Err("assistant prompt is empty".into());
    }
    let model = valid_model_name(&cfg.model)?;
    let ep = parse_base_url(&cfg.base_url)?;
    let api_key = resolve_api_key(cfg, ep.host)?;
    match cfg.provider {
        ProviderKind::OpenAiCompat => {
            let body = build_openai_chat_request(cfg, ctx);
            let raw = post_with_auth(
                cfg.provider,
                &ep,
                &format!("{}/chat/completions", ep.base_path),
                "application/json",
                body.as_bytes(),
                api_key,
            )?;
            parse_openai_chat_response(&raw)
        }
        ProviderKind::Gemini => {
            let body = build_gemini_request(ctx);
            let raw = post_with_auth(
                cfg.provider,
                &ep,
                &format!("{}/models/{model}:generateContent", ep.base_path),
                "application/json",
                body.as_bytes(),
                api_key,
            )?;
            parse_gemini_response(&raw)
        }
    }
}

fn obj<const N: usize>(entries: [(&str, Value); N]) -> Value {
    Value::Object(
        entries
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect(),
    )
}

fn build_context_text(ctx: &AssistantContext) -> String {
    let nodes: Vec<Value> = ctx
        .ui_nodes
        .iter()
        .take(MAX_UI_NODES)
        .map(|n| {
            let bounds = Value::Array(
                n.bounds
                    .iter()
                    .map(|&b| Value::Number(f64::from(b)))
                    .collect(),
            );
            let mut m = BTreeMap::from([
                (
                    "name".into(),
                    Value::String(if n.is_password {
                        "[REDACTED]".into()
                    } else {
                        n.name.clone()
                    }),
                ),
                ("role".into(), Value::String(n.role.clone())),
                ("bounds".into(), bounds),
                ("enabled".into(), Value::Bool(n.enabled)),
                ("is_password".into(), Value::Bool(n.is_password)),
            ]);
            if !n.is_password
                && let Some(preview) = &n.value_preview
            {
                m.insert("value_preview".into(), Value::String(preview.clone()));
            }
            Value::Object(m)
        })
        .collect();
    let mut out = format!("User request: {}", ctx.prompt);
    if let Some(s) = &ctx.screen {
        let _ = write!(
            out,
            "\nScreen: {}x{} rect={:?} window={:?}",
            s.width, s.height, s.screen_rect, s.target_title
        );
    }
    let _ = write!(out, "\nUI nodes: {}", Value::Array(nodes).to_json_string());
    out
}

fn extract_gemini_text(body: &str) -> Result<String, String> {
    let root = Value::parse(body)?;
    if let Some(msg) = root
        .get("error")
        .and_then(|e| e.get("message"))
        .and_then(Value::as_str)
    {
        return Err(format!("provider error: {msg}"));
    }
    let parts = root
        .get("candidates")
        .and_then(Value::as_array)
        .and_then(|a| a.first())
        .and_then(|c| c.get("content"))
        .and_then(|c| c.get("parts"))
        .and_then(Value::as_array)
        .ok_or_else(|| "missing candidates[0].content.parts".to_string())?;
    let text = parts
        .iter()
        .filter(|p| p.get("thought").and_then(Value::as_bool) != Some(true))
        .filter_map(|p| p.get("text").and_then(Value::as_str))
        .collect::<Vec<_>>()
        .join("\n");
    if text.trim().is_empty() {
        return Err("Gemini response contained no text parts".into());
    }
    Ok(text)
}

fn extract_reply_from_text(raw: &str) -> Result<ProviderReply, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("provider returned empty text".into());
    }
    if trimmed.starts_with('{')
        && let Ok(val) = Value::parse(trimmed)
    {
        return reply_from_json(&val, "");
    }
    if let Some((prose, fenced)) = extract_fenced_json(trimmed)
        && let Ok(val) = Value::parse(fenced)
    {
        return reply_from_json(&val, &prose);
    }
    if let (Some(start), Some(end)) = (trimmed.find('{'), trimmed.rfind('}'))
        && start < end
        && let Ok(val) = Value::parse(&trimmed[start..=end])
    {
        return reply_from_json(&val, trimmed[..start].trim());
    }
    Ok(ProviderReply {
        answer_text: trimmed.to_string(),
        plan: None,
    })
}

fn extract_fenced_json(s: &str) -> Option<(String, &str)> {
    let open = s.find("```")?;
    let nl = s[open + 3..].find('\n')?;
    let start = open + 3 + nl + 1;
    let close = start + s[start..].find("```")?;
    let prose = format!("{} {}", s[..open].trim(), s[close + 3..].trim())
        .trim()
        .to_string();
    Some((prose, s[start..close].trim()))
}

fn reply_from_json(val: &Value, fallback_prose: &str) -> Result<ProviderReply, String> {
    let plan = match val.get("plan") {
        Some(Value::Null) => None,
        Some(p) => Some(parse_action_plan(p)?),
        None if val.get("steps").is_some() => Some(parse_action_plan(val)?),
        None => None,
    };
    let answer_text = ["answer", "answer_text", "reply", "message", "text"]
        .into_iter()
        .find_map(|k| val.get(k).and_then(Value::as_str))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| (!fallback_prose.is_empty()).then(|| fallback_prose.to_string()))
        .or_else(|| {
            plan.as_ref()
                .map(|p| p.summary.clone())
                .filter(|s| !s.is_empty())
        })
        .unwrap_or_else(|| "Action plan ready.".into());
    Ok(ProviderReply { answer_text, plan })
}

fn parse_action_plan(val: &Value) -> Result<ActionPlan, String> {
    let summary = val
        .get("summary")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let arr = val
        .get("steps")
        .and_then(Value::as_array)
        .ok_or_else(|| "action plan missing 'steps' array".to_string())?;
    let mut steps = Vec::with_capacity(arr.len());
    for step in arr {
        let kind = ["type", "action", "kind"]
            .into_iter()
            .find_map(|k| step.get(k).and_then(Value::as_str))
            .ok_or_else(|| "action step missing 'type'".to_string())?
            .to_ascii_lowercase();
        let action = match kind.as_str() {
            "click" => DesktopAction::Click {
                x: req_i32(step, "x")?,
                y: req_i32(step, "y")?,
            },
            "double_click" | "doubleclick" => DesktopAction::DoubleClick {
                x: req_i32(step, "x")?,
                y: req_i32(step, "y")?,
            },
            "scroll" => DesktopAction::Scroll {
                x: req_i32(step, "x")?,
                y: req_i32(step, "y")?,
                delta_y: req_i32(step, "delta_y").or_else(|_| req_i32(step, "dy"))?,
            },
            "type_text" | "typetext" | "type" => DesktopAction::TypeText {
                text: step
                    .get("text")
                    .and_then(Value::as_str)
                    .ok_or_else(|| "type_text missing 'text'".to_string())?
                    .to_string(),
            },
            "shortcut" | "hotkey" => DesktopAction::Shortcut {
                keys: step
                    .get("keys")
                    .and_then(Value::as_array)
                    .ok_or_else(|| "shortcut missing 'keys'".to_string())?
                    .iter()
                    .map(|k| {
                        k.as_str()
                            .map(str::to_string)
                            .ok_or_else(|| "shortcut key must be string".to_string())
                    })
                    .collect::<Result<Vec<_>, _>>()?,
            },
            "wait_ms" | "waitms" | "wait" => DesktopAction::WaitMs {
                ms: step
                    .get("ms")
                    .and_then(Value::as_u64)
                    .ok_or_else(|| "wait_ms missing 'ms'".to_string())?,
            },
            _ => return Err(format!("unsupported desktop action '{kind}'")),
        };
        steps.push(action);
    }
    Ok(ActionPlan { summary, steps })
}

fn req_i32(obj: &Value, key: &str) -> Result<i32, String> {
    let n = obj
        .get(key)
        .and_then(Value::as_i64)
        .ok_or_else(|| format!("missing integer '{key}'"))?;
    i32::try_from(n).map_err(|_| format!("'{key}' out of i32 range"))
}

struct ParsedEndpoint<'a> {
    is_https: bool,
    host: &'a str,
    port: u16,
    base_path: &'a str,
}

fn parse_base_url(raw: &str) -> Result<ParsedEndpoint<'_>, String> {
    let (is_https, def_port, rest) = if let Some(r) = raw.trim().strip_prefix("https://") {
        (true, 443, r)
    } else if let Some(r) = raw.trim().strip_prefix("http://") {
        (false, 80, r)
    } else {
        return Err("base_url must begin with http:// or https://".into());
    };
    let (auth, base_path) = match rest.find('/') {
        Some(i) => (&rest[..i], rest[i..].trim_end_matches('/')),
        None => (rest, ""),
    };
    if auth.is_empty() || auth.contains(['@', '?', '#']) || auth.chars().any(char::is_whitespace) {
        return Err("invalid host authority in base_url".into());
    }
    let (host, port) = if let Some(inner) = auth.strip_prefix('[') {
        let close = inner
            .find(']')
            .ok_or_else(|| "unclosed IPv6 host".to_string())?;
        let rem = &inner[close + 1..];
        let port = match rem.strip_prefix(':') {
            Some(p) => p.parse().map_err(|_| "invalid port".to_string())?,
            None if rem.is_empty() => def_port,
            None => return Err("invalid IPv6 authority".into()),
        };
        (&inner[..close], port)
    } else if let Some((h, p)) = auth.rsplit_once(':') {
        (h, p.parse().map_err(|_| "invalid port".to_string())?)
    } else {
        (auth, def_port)
    };
    if host.is_empty() || port == 0 {
        return Err("invalid host or port".into());
    }
    Ok(ParsedEndpoint {
        is_https,
        host,
        port,
        base_path,
    })
}

fn valid_model_name(model: &str) -> Result<&str, String> {
    let m = model.trim();
    if m.is_empty() || m.contains(['/', '?', '#']) || m.chars().any(char::is_whitespace) {
        return Err("invalid assistant model identifier".into());
    }
    Ok(m)
}

fn resolve_api_key<'a>(cfg: &'a AssistantConfig, host: &str) -> Result<Option<&'a str>, String> {
    if let Some(k) = cfg
        .api_key
        .as_deref()
        .map(str::trim)
        .filter(|k| !k.is_empty())
    {
        return Ok(Some(k));
    }
    let h = host.to_ascii_lowercase();
    if h == "localhost" || h == "::1" || h == "127.0.0.1" || h.starts_with("127.") {
        Ok(None)
    } else {
        Err("missing API key for cloud provider endpoint".into())
    }
}

fn sanitize_error(msg: &str, api_key: Option<&str>) -> String {
    match api_key.filter(|k| !k.is_empty()) {
        Some(k) => msg.replace(k, "[REDACTED]"),
        None => msg.to_string(),
    }
}

struct WinHttpHandle(*mut core::ffi::c_void);
impl WinHttpHandle {
    fn new(raw: *mut core::ffi::c_void) -> Option<Self> {
        (!raw.is_null()).then_some(Self(raw))
    }
}
impl Drop for WinHttpHandle {
    fn drop(&mut self) {
        // SAFETY: handle came from WinHttpOpen/Connect/OpenRequest and is closed once on drop.
        if !self.0.is_null() {
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
        }
    }
}

fn post_with_auth(
    provider: ProviderKind,
    ep: &ParsedEndpoint<'_>,
    path: &str,
    ct: &str,
    body: &[u8],
    api_key: Option<&str>,
) -> Result<String, String> {
    let auth = api_key.map(|k| match provider {
        ProviderKind::OpenAiCompat => format!("Authorization: Bearer {k}"),
        ProviderKind::Gemini => format!("x-goog-api-key: {k}"),
    });
    let len =
        u32::try_from(body.len()).map_err(|_| "request body exceeds u32 length".to_string())?;
    // SAFETY: static agent literal and null proxy pointers for automatic system proxy detection.
    let session = WinHttpHandle::new(unsafe {
        WinHttpOpen(
            w!("InvIsland/0.1"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        )
    })
    .ok_or_else(|| format!("WinHttpOpen failed: {}", WinError::from_thread()))?;
    // SAFETY: session handle is open.
    unsafe { WinHttpSetTimeouts(session.0, 10_000, 10_000, 30_000, 60_000) }
        .map_err(|e| format!("WinHttpSetTimeouts failed: {e}"))?;
    let host_w = HSTRING::from(ep.host);
    // SAFETY: session is open and host_w outlives WinHttpConnect.
    let connect = WinHttpHandle::new(unsafe { WinHttpConnect(session.0, &host_w, ep.port, 0) })
        .ok_or_else(|| format!("WinHttpConnect failed: {}", WinError::from_thread()))?;
    let path_w = HSTRING::from(path);
    let flags = if ep.is_https {
        WINHTTP_FLAG_SECURE
    } else {
        WINHTTP_OPEN_REQUEST_FLAGS(0)
    };
    // SAFETY: connect is open and path_w outlives WinHttpOpenRequest.
    let req = WinHttpHandle::new(unsafe {
        WinHttpOpenRequest(
            connect.0,
            w!("POST"),
            &path_w,
            PCWSTR::null(),
            PCWSTR::null(),
            core::ptr::null(),
            flags,
        )
    })
    .ok_or_else(|| format!("WinHttpOpenRequest failed: {}", WinError::from_thread()))?;
    for hdr in [
        format!("Content-Type: {ct}"),
        "Accept: application/json".into(),
    ]
    .into_iter()
    .chain(auth)
    {
        let wide: Vec<u16> = hdr.encode_utf16().collect();
        // SAFETY: req is open and wide matches exact UTF-16 code unit count.
        unsafe {
            WinHttpAddRequestHeaders(
                req.0,
                &wide,
                WINHTTP_ADDREQ_FLAG_ADD | WINHTTP_ADDREQ_FLAG_REPLACE,
            )
        }
        .map_err(|e| sanitize_error(&format!("WinHttpAddRequestHeaders failed: {e}"), api_key))?;
    }
    let optional = (!body.is_empty()).then(|| body.as_ptr().cast());
    // SAFETY: req is open and optional points to body[..len] for synchronous send.
    unsafe { WinHttpSendRequest(req.0, None, optional, len, len, 0) }
        .map_err(|e| sanitize_error(&format!("WinHttpSendRequest failed: {e}"), api_key))?;
    // SAFETY: req was sent synchronously.
    unsafe { WinHttpReceiveResponse(req.0, core::ptr::null_mut()) }
        .map_err(|e| sanitize_error(&format!("WinHttpReceiveResponse failed: {e}"), api_key))?;
    let (mut status, mut sz) = (0_u32, 4_u32);
    // SAFETY: status is 4-byte DWORD output for WINHTTP_QUERY_FLAG_NUMBER.
    unsafe {
        WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some(core::ptr::from_mut(&mut status).cast()),
            &mut sz,
            core::ptr::null_mut(),
        )
    }
    .map_err(|e| sanitize_error(&format!("WinHttpQueryHeaders failed: {e}"), api_key))?;
    let (mut raw, mut chunk) = (Vec::new(), [0_u8; 16 * 1024]);
    loop {
        let rem = MAX_RESPONSE_BYTES.saturating_sub(raw.len());
        let to_read = if rem == 0 { 1 } else { rem.min(chunk.len()) } as u32;
        let mut read = 0_u32;
        // SAFETY: chunk has at least to_read writable bytes.
        unsafe { WinHttpReadData(req.0, chunk.as_mut_ptr().cast(), to_read, &mut read) }
            .map_err(|e| sanitize_error(&format!("WinHttpReadData failed: {e}"), api_key))?;
        if read == 0 {
            break;
        }
        if rem == 0 {
            return Err("provider response exceeded 4 MiB cap".into());
        }
        raw.extend_from_slice(&chunk[..read as usize]);
    }
    if !(200..300).contains(&status) {
        let snippet: String = String::from_utf8_lossy(&raw).chars().take(240).collect();
        return Err(sanitize_error(
            &format!("provider HTTP {status}: {snippet}"),
            api_key,
        ));
    }
    String::from_utf8(raw).map_err(|_| "provider returned invalid UTF-8".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assistant::{ScreenFrame, UiNode};

    fn cfg(provider: ProviderKind, base_url: &str, api_key: Option<&str>) -> AssistantConfig {
        AssistantConfig {
            provider,
            base_url: base_url.into(),
            model: "test-model".into(),
            api_key: api_key.map(str::to_string),
            speak_replies: false,
        }
    }

    fn sample_ctx() -> AssistantContext {
        AssistantContext {
            prompt: "Click save".into(),
            screen: Some(ScreenFrame {
                jpeg_bytes: vec![0xff, 0xd8, 0xff],
                width: 1280,
                height: 720,
                screen_rect: [0, 0, 1280, 720],
                target_title: "Editor".into(),
            }),
            ui_nodes: vec![
                UiNode {
                    name: "Save".into(),
                    role: "Button".into(),
                    bounds: [10, 20, 90, 50],
                    enabled: true,
                    is_password: false,
                    value_preview: None,
                },
                UiNode {
                    name: "super-secret".into(),
                    role: "Edit".into(),
                    bounds: [10, 60, 190, 90],
                    enabled: true,
                    is_password: true,
                    value_preview: Some("hunter2".into()),
                },
            ],
            self_hwnd_isize: 0,
        }
    }

    #[test]
    fn rejects_missing_cloud_key_and_never_leaks_key() {
        let err = complete_turn(
            &cfg(
                ProviderKind::OpenAiCompat,
                "https://api.openai.com/v1",
                None,
            ),
            &sample_ctx(),
        )
        .unwrap_err();
        assert!(err.contains("missing API key"));
        let local = cfg(
            ProviderKind::OpenAiCompat,
            "http://127.0.0.1:11434/v1",
            None,
        );
        let ep = parse_base_url(&local.base_url).unwrap();
        assert!(!ep.is_https && resolve_api_key(&local, ep.host).unwrap().is_none());
        assert_eq!(
            sanitize_error("fail sk-secret", Some("sk-secret")),
            "fail [REDACTED]"
        );
    }

    #[test]
    fn builds_and_parses_openai_and_gemini_fixtures() {
        let oai_req = build_openai_chat_request(
            &cfg(
                ProviderKind::OpenAiCompat,
                "https://api.openai.com/v1",
                Some("k"),
            ),
            &sample_ctx(),
        );
        assert!(
            !oai_req.contains("hunter2")
                && !oai_req.contains("super-secret")
                && oai_req.contains("data:image/jpeg;base64,/9j/")
        );
        let oai_resp = r#"{"choices":[{"message":{"content":"Sure:\n```json\n{\"answer\":\"Clicking Save\",\"plan\":{\"summary\":\"Click\",\"steps\":[{\"type\":\"click\",\"x\":45,\"y\":35}]}}\n```"}}]}"#;
        let parsed_oai = parse_openai_chat_response(oai_resp).unwrap();
        assert_eq!(parsed_oai.answer_text, "Clicking Save");
        assert_eq!(
            parsed_oai.plan.unwrap().steps,
            vec![DesktopAction::Click { x: 45, y: 35 }]
        );

        let gem_req = build_gemini_request(&sample_ctx());
        assert!(gem_req.contains("inlineData") && gem_req.contains("image/jpeg"));
        let gem_resp = r#"{"candidates":[{"content":{"parts":[{"text":"{\"answer\":\"Scrolled\",\"plan\":{\"summary\":\"Scroll\",\"steps\":[{\"type\":\"scroll\",\"x\":100,\"y\":200,\"delta_y\":-120}]}}"}]}}]}"#;
        let parsed_gem = parse_gemini_response(gem_resp).unwrap();
        assert_eq!(parsed_gem.answer_text, "Scrolled");
        assert_eq!(
            parsed_gem.plan.unwrap().steps,
            vec![DesktopAction::Scroll {
                x: 100,
                y: 200,
                delta_y: -120
            }]
        );
    }

    #[test]
    fn builds_multipart_wav_stt_payload() {
        let (ct, body) = build_openai_multipart_stt("whisper-1", b"RIFFdemo");
        assert!(ct.starts_with("multipart/form-data; boundary="));
        let txt = String::from_utf8_lossy(&body);
        assert!(
            txt.contains("name=\"model\"\r\n\r\nwhisper-1")
                && txt.contains("filename=\"speech.wav\"")
                && txt.contains("audio/wav\r\n\r\nRIFFdemo")
        );
    }
}
