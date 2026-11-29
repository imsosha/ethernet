use std::collections::HashSet;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use native_tls::{Protocol, TlsConnector};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::Emitter;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio_native_tls::TlsConnector as TokioTlsConnector;

use crate::{security, settings};

const REQUEST_TIMEOUT: Duration = Duration::from_secs(90);
const MAX_MODEL_FILE_BYTES: u64 = 256 * 1024 * 1024;
const ALLOWED_MODEL_FILES: [&str; 12] = [
    "config.json",
    "generation_config.json",
    "preprocessor_config.json",
    "tokenizer.json",
    "tokenizer_config.json",
    "added_tokens.json",
    "special_tokens_map.json",
    "vocab.json",
    "merges.txt",
    "normalizer.json",
    "onnx/encoder_model_quantized.onnx",
    "onnx/decoder_model_merged_quantized.onnx",
];

static ACTIVE_DOWNLOADS: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();

fn active_downloads() -> &'static Mutex<HashSet<String>> {
    ACTIVE_DOWNLOADS.get_or_init(|| Mutex::new(HashSet::new()))
}

struct DownloadGuard(String);

impl Drop for DownloadGuard {
    fn drop(&mut self) {
        if let Ok(mut guard) = active_downloads().lock() {
            guard.remove(&self.0);
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct WhisperModelSpec {
    pub id: &'static str,
    pub repo: &'static str,
    pub name: &'static str,
    pub estimated_bytes: u64,
}

const WHISPER_MODELS: [WhisperModelSpec; 3] = [
    WhisperModelSpec {
        id: "whisper-tiny",
        repo: "onnx-community/whisper-tiny",
        name: "Whisper Tiny",
        estimated_bytes: 45_400_000,
    },
    WhisperModelSpec {
        id: "whisper-base",
        repo: "onnx-community/whisper-base",
        name: "Whisper Base",
        estimated_bytes: 81_400_000,
    },
    WhisperModelSpec {
        id: "whisper-small",
        repo: "onnx-community/whisper-small",
        name: "Whisper Small",
        estimated_bytes: 253_500_000,
    },
];

pub fn find_model_spec(model_id: &str) -> Option<WhisperModelSpec> {
    let clean = model_id.trim().to_ascii_lowercase();
    WHISPER_MODELS.iter().copied().find(|m| m.id == clean)
}

pub fn is_valid_model_id(model_id: &str) -> bool {
    find_model_spec(model_id).is_some()
}

pub fn is_valid_model_relpath(relpath: &str) -> bool {
    let trimmed = relpath.trim().trim_start_matches('/');
    if trimmed.is_empty()
        || trimmed.len() > 128
        || trimmed.contains("..")
        || trimmed.contains('\\')
        || trimmed.contains('\0')
    {
        return false;
    }
    if trimmed == "manifest.json" {
        return true;
    }
    ALLOWED_MODEL_FILES.contains(&trimmed)
}

pub fn is_allowed_hf_host(host: &str) -> bool {
    let lower = host.trim().to_ascii_lowercase();
    lower == "huggingface.co"
        || lower.ends_with(".huggingface.co")
        || lower == "hf.co"
        || lower.ends_with(".hf.co")
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TranscriberSettings {
    pub enabled: bool,
    pub model: String,
    pub language: String,
    pub idle_unload_minutes: f64,
}

impl Default for TranscriberSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            model: "whisper-base".to_string(),
            language: "auto".to_string(),
            idle_unload_minutes: 2.5,
        }
    }
}

fn sanitize_language(raw: &str) -> String {
    let clean = raw.trim().to_ascii_lowercase();
    if clean.is_empty() || clean == "auto" {
        return "auto".to_string();
    }
    if clean.len() <= 24 && clean.bytes().all(|b| b.is_ascii_lowercase() || b == b'-' || b == b'_') {
        clean
    } else {
        "auto".to_string()
    }
}

fn sanitize_settings(raw: Value) -> TranscriberSettings {
    let mut out = TranscriberSettings::default();
    if let Some(obj) = raw.as_object() {
        if let Some(v) = obj.get("enabled").and_then(Value::as_bool) {
            out.enabled = v;
        }
        if let Some(m) = obj.get("model").and_then(Value::as_str) {
            let clean = m.trim().to_ascii_lowercase();
            if is_valid_model_id(&clean) {
                out.model = clean;
            }
        }
        if let Some(l) = obj.get("language").and_then(Value::as_str) {
            out.language = sanitize_language(l);
        }
        if let Some(mins) = obj.get("idleUnloadMinutes").and_then(Value::as_f64) {
            if mins.is_finite() {
                out.idle_unload_minutes = mins.clamp(0.5, 60.0);
            }
        }
    }
    out
}

pub fn get_settings() -> Value {
    let root = settings::read_settings();
    let parsed = root
        .get("transcriberSettings")
        .cloned()
        .map(sanitize_settings)
        .unwrap_or_default();
    serde_json::to_value(parsed).unwrap_or_else(|_| serde_json::json!({}))
}

pub fn set_settings(next_raw: Value) -> Result<Value, String> {
    let sanitized = sanitize_settings(next_raw);
    let mut root = settings::read_settings();
    let val = serde_json::to_value(&sanitized).map_err(|e| e.to_string())?;
    if let Some(obj) = root.as_object_mut() {
        obj.insert("transcriberSettings".to_string(), val.clone());
        settings::write_settings(&root)?;
        return Ok(val);
    }
    Err("Failed to update settings".to_string())
}

fn dir_size_bytes(dir: &Path) -> u64 {
    let mut sum = 0u64;
    if let Ok(rd) = fs::read_dir(dir) {
        for entry in rd.flatten() {
            let p = entry.path();
            if p.is_file() {
                if let Ok(meta) = p.metadata() {
                    sum = sum.saturating_add(meta.len());
                }
            } else if p.is_dir() {
                sum = sum.saturating_add(dir_size_bytes(&p));
            }
        }
    }
    sum
}

fn is_model_complete(model_dir: &Path) -> bool {
    if !model_dir.join("manifest.json").is_file() {
        return false;
    }
    ALLOWED_MODEL_FILES.iter().all(|rel| model_dir.join(rel).is_file())
}

pub fn list_models() -> Value {
    let root = settings::get_transcriptions_dir();
    let mut total_bytes: u64 = 0;
    let items: Vec<Value> = WHISPER_MODELS
        .iter()
        .map(|spec| {
            let dir = root.join(spec.id);
            let installed = is_model_complete(&dir);
            let installed_bytes = if installed { dir_size_bytes(&dir) } else { 0 };
            total_bytes = total_bytes.saturating_add(installed_bytes);
            serde_json::json!({
                "id": spec.id,
                "name": spec.name,
                "repo": spec.repo,
                "estimatedBytes": spec.estimated_bytes,
                "installed": installed,
                "installedBytes": installed_bytes,
            })
        })
        .collect();

    serde_json::json!({
        "models": items,
        "totalBytes": total_bytes
    })
}

fn build_verified_tls() -> Result<TokioTlsConnector, String> {
    let connector = TlsConnector::builder()
        .min_protocol_version(Some(Protocol::Tlsv12))
        .build()
        .map_err(|e| format!("TLS init error: {}", e))?;
    Ok(TokioTlsConnector::from(connector))
}

fn parse_allowed_https_url(raw_url: &str) -> Result<(String, String), String> {
    let url = tauri::Url::parse(raw_url).map_err(|e| format!("Invalid URL: {}", e))?;
    if url.scheme() != "https" {
        return Err("Only HTTPS URLs are permitted".to_string());
    }
    if url.port().is_some() {
        return Err("Non-default HTTPS ports are not permitted".to_string());
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err("URL credentials are not permitted".to_string());
    }
    let host = url.host_str().ok_or_else(|| "Missing host".to_string())?;
    if !is_allowed_hf_host(host) {
        return Err(format!("Blocked non-HuggingFace host: {}", host));
    }
    let mut path_and_query = url.path().to_string();
    if path_and_query.is_empty() {
        path_and_query.push('/');
    }
    if let Some(q) = url.query() {
        path_and_query.push('?');
        path_and_query.push_str(q);
    }
    if path_and_query.contains('\r') || path_and_query.contains('\n') {
        return Err("Invalid control characters in URL path".to_string());
    }
    Ok((host.to_ascii_lowercase(), path_and_query))
}

async fn read_chunked_body_to_file<R: AsyncBufReadExt + Unpin>(
    reader: &mut R,
    file: &mut File,
    mut on_bytes: impl FnMut(u64),
) -> Result<u64, String> {
    let mut received: u64 = 0;
    loop {
        let mut size_line = String::new();
        let n = reader.read_line(&mut size_line).await.map_err(|e| e.to_string())?;
        if n == 0 {
            return Err("Unexpected EOF during chunked response".to_string());
        }
        let hex_len = size_line.split(';').next().unwrap_or("").trim();
        let chunk_len = usize::from_str_radix(hex_len, 16)
            .map_err(|_| format!("Invalid chunk length header: {}", hex_len))?;
        if chunk_len == 0 {
            loop {
                let mut trailer = String::new();
                let tn = reader.read_line(&mut trailer).await.map_err(|e| e.to_string())?;
                if tn == 0 || trailer == "\r\n" || trailer == "\n" {
                    break;
                }
            }
            break;
        }

        let mut remaining = chunk_len;
        let mut buf = [0u8; 32 * 1024];
        while remaining > 0 {
            let to_read = remaining.min(buf.len());
            reader.read_exact(&mut buf[..to_read]).await.map_err(|e| e.to_string())?;
            received += to_read as u64;
            if received > MAX_MODEL_FILE_BYTES {
                return Err("Whisper model file exceeded maximum allowed size".to_string());
            }
            file.write_all(&buf[..to_read])
                .map_err(|e| format!("Disk write error: {}", e))?;
            on_bytes(received);
            remaining -= to_read;
        }

        let mut crlf = [0u8; 2];
        reader.read_exact(&mut crlf).await.map_err(|e| e.to_string())?;
    }
    Ok(received)
}

async fn https_download_to_file(
    initial_url: &str,
    file: &mut File,
    mut on_progress: impl FnMut(u64),
) -> Result<u64, String> {
    let mut current_url = initial_url.to_string();
    let tls_connector = build_verified_tls()?;

    for _redirect in 0..=5 {
        let (host, path_and_query) = parse_allowed_https_url(&current_url)?;
        let addr = format!("{}:443", host);
        let tcp = tokio::time::timeout(REQUEST_TIMEOUT, TcpStream::connect(&addr))
            .await
            .map_err(|_| format!("Connection timed out: {}", host))?
            .map_err(|e| format!("TCP connect error ({}): {}", host, e))?;

        let tls = tokio::time::timeout(REQUEST_TIMEOUT, tls_connector.connect(&host, tcp))
            .await
            .map_err(|_| format!("TLS handshake timed out: {}", host))?
            .map_err(|e| format!("TLS error ({}): {}", host, e))?;

        let (read_half, mut write_half) = tokio::io::split(tls);
        let req_text = format!(
            "GET {} HTTP/1.1\r\nHost: {}\r\nUser-Agent: EthernetDesktop/1.0\r\nAccept: */*\r\nAccept-Encoding: identity\r\nConnection: close\r\n\r\n",
            path_and_query, host
        );
        tokio::time::timeout(REQUEST_TIMEOUT, write_half.write_all(req_text.as_bytes()))
            .await
            .map_err(|_| "HTTP write timed out".to_string())?
            .map_err(|e| format!("HTTP write error: {}", e))?;

        let mut reader = BufReader::with_capacity(64 * 1024, read_half);
        let mut status_line = String::new();
        tokio::time::timeout(REQUEST_TIMEOUT, reader.read_line(&mut status_line))
            .await
            .map_err(|_| "HTTP status read timed out".to_string())?
            .map_err(|e| format!("HTTP status error: {}", e))?;

        let status_code = status_line
            .split_whitespace()
            .nth(1)
            .and_then(|s| s.parse::<u16>().ok())
            .ok_or_else(|| format!("Malformed HTTP status: {}", status_line.trim()))?;

        let mut content_length: Option<u64> = None;
        let mut is_chunked = false;
        let mut location_hdr: Option<String> = None;

        let mut header_count = 0usize;
        loop {
            let mut line = String::new();
            let n = tokio::time::timeout(REQUEST_TIMEOUT, reader.read_line(&mut line))
                .await
                .map_err(|_| "HTTP header read timed out".to_string())?
                .map_err(|e| format!("HTTP header error: {}", e))?;
            if n > 8192 {
                return Err("HTTP header line exceeded maximum allowed size".to_string());
            }
            if n == 0 || line == "\r\n" || line == "\n" {
                break;
            }
            header_count += 1;
            if header_count > 128 {
                return Err("HTTP response contained too many headers".to_string());
            }
            if let Some((k, v)) = line.split_once(':') {
                let key = k.trim().to_ascii_lowercase();
                let val = v.trim();
                if key == "content-length" {
                    content_length = val.parse::<u64>().ok();
                } else if key == "transfer-encoding" && val.to_ascii_lowercase().contains("chunked") {
                    is_chunked = true;
                } else if key == "location" {
                    location_hdr = Some(val.to_string());
                }
            }
        }

        if matches!(status_code, 301 | 302 | 303 | 307 | 308) {
            let loc = location_hdr.ok_or_else(|| "Redirect missing Location header".to_string())?;
            let resolved = tauri::Url::parse(&current_url)
                .and_then(|base| base.join(&loc))
                .map_err(|e| format!("Invalid redirect URL: {}", e))?;
            current_url = resolved.to_string();
            continue;
        }

        if status_code != 200 {
            return Err(format!("HTTP error {} from {}", status_code, host));
        }

        if is_chunked {
            return read_chunked_body_to_file(&mut reader, file, on_progress).await;
        }

        if let Some(expected_len) = content_length {
            if expected_len > MAX_MODEL_FILE_BYTES {
                return Err("Whisper model file exceeds maximum allowed size".to_string());
            }
            let mut remaining = expected_len;
            let mut received: u64 = 0;
            let mut buf = [0u8; 32 * 1024];
            while remaining > 0 {
                let to_read = (remaining as usize).min(buf.len());
                let n = tokio::time::timeout(REQUEST_TIMEOUT, reader.read(&mut buf[..to_read]))
                    .await
                    .map_err(|_| "HTTP body read timed out".to_string())?
                    .map_err(|e| format!("HTTP body error: {}", e))?;
                if n == 0 {
                    return Err("Unexpected EOF reading HTTP body".to_string());
                }
                received += n as u64;
                remaining -= n as u64;
                file.write_all(&buf[..n])
                    .map_err(|e| format!("Disk write error: {}", e))?;
                on_progress(received);
            }
            return Ok(received);
        }

        let mut received: u64 = 0;
        let mut buf = [0u8; 32 * 1024];
        loop {
            let n = tokio::time::timeout(REQUEST_TIMEOUT, reader.read(&mut buf))
                .await
                .map_err(|_| "HTTP body read timed out".to_string())?
                .map_err(|e| format!("HTTP body error: {}", e))?;
            if n == 0 {
                break;
            }
            received += n as u64;
            if received > MAX_MODEL_FILE_BYTES {
                return Err("Whisper model file exceeded maximum allowed size".to_string());
            }
            file.write_all(&buf[..n])
                .map_err(|e| format!("Disk write error: {}", e))?;
            on_progress(received);
        }
        return Ok(received);
    }

    Err("Too many redirects".to_string())
}

pub async fn download_model(app: &tauri::AppHandle, model_id: &str) -> Result<Value, String> {
    let spec = find_model_spec(model_id).ok_or_else(|| format!("Unknown Whisper model: {}", model_id))?;
    let clean_id = spec.id.to_string();

    {
        let mut active = active_downloads().lock().map_err(|_| "Lock error".to_string())?;
        if active.contains(&clean_id) {
            return Err("Download already in progress for this Whisper model".to_string());
        }
        active.insert(clean_id.clone());
    }
    let _guard = DownloadGuard(clean_id.clone());

    let target_dir = security::resolve_contained_path(&settings::get_transcriptions_dir(), spec.id)
        .ok_or_else(|| "Invalid model directory".to_string())?;
    fs::create_dir_all(target_dir.join("onnx"))
        .map_err(|e| format!("Failed to create model directory: {}", e))?;

    let total_est = spec.estimated_bytes.max(1);
    let mut completed_before: u64 = 0;
    let mut file_sizes: Vec<(String, u64)> = Vec::with_capacity(ALLOWED_MODEL_FILES.len());

    for relpath in ALLOWED_MODEL_FILES {
        let final_path = security::resolve_contained_path(&target_dir, relpath)
            .ok_or_else(|| "Path escape rejected".to_string())?;
        if let Some(parent) = final_path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("Dir create error: {}", e))?;
        }
        let tmp_name = format!(
            "{}.tmp",
            final_path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("file")
        );
        let tmp_path = final_path.with_file_name(tmp_name);

        let url = format!("https://huggingface.co/{}/resolve/main/{}", spec.repo, relpath);
        let mut file = File::create(&tmp_path).map_err(|e| format!("Temp file error: {}", e))?;
        let mut last_emit_pct: u64 = 999;

        let id_clone = clean_id.clone();
        let file_clone = relpath.to_string();
        let dl_res = https_download_to_file(&url, &mut file, |file_loaded| {
            let aggregate = completed_before.saturating_add(file_loaded).min(total_est);
            let pct = ((aggregate * 100) / total_est).min(99);
            if pct != last_emit_pct {
                last_emit_pct = pct;
                let _ = app.emit(
                    "ethernet:transcriber-download-progress",
                    serde_json::json!({
                        "model": id_clone,
                        "file": file_clone,
                        "loaded": aggregate,
                        "total": total_est,
                        "percent": pct
                    }),
                );
            }
        })
        .await;

        drop(file);
        let written_bytes = match dl_res {
            Ok(bytes) => bytes,
            Err(err) => {
                let _ = fs::remove_file(&tmp_path);
                return Err(err);
            }
        };

        fs::rename(&tmp_path, &final_path).map_err(|e| {
            let _ = fs::remove_file(&tmp_path);
            format!("Failed to finalize {}: {}", relpath, e)
        })?;

        completed_before = completed_before.saturating_add(written_bytes);
        file_sizes.push((relpath.to_string(), written_bytes));
    }

    let manifest = serde_json::json!({
        "id": spec.id,
        "name": spec.name,
        "repo": spec.repo,
        "files": file_sizes.iter().map(|(f, sz)| serde_json::json!({ "name": f, "size": sz })).collect::<Vec<_>>()
    });
    let manifest_bytes = serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?;
    fs::write(target_dir.join("manifest.json"), manifest_bytes)
        .map_err(|e| format!("Failed to write manifest: {}", e))?;

    let final_bytes = dir_size_bytes(&target_dir);
    let _ = app.emit(
        "ethernet:transcriber-download-progress",
        serde_json::json!({
            "model": clean_id,
            "file": "",
            "loaded": final_bytes,
            "total": final_bytes,
            "percent": 100
        }),
    );

    Ok(serde_json::json!({
        "id": spec.id,
        "bytes": final_bytes
    }))
}

pub fn delete_model(model_id: &str) -> Result<bool, String> {
    let spec = find_model_spec(model_id).ok_or_else(|| "Unknown Whisper model".to_string())?;
    let dir = security::resolve_contained_path(&settings::get_transcriptions_dir(), spec.id)
        .ok_or_else(|| "Invalid directory".to_string())?;
    if dir.exists() && dir.is_dir() {
        fs::remove_dir_all(&dir).map_err(|e| format!("Delete error: {}", e))?;
    }
    Ok(true)
}

pub fn clear_all() -> Result<bool, String> {
    let dir = settings::get_transcriptions_dir();
    if let Ok(rd) = fs::read_dir(&dir) {
        for entry in rd.flatten() {
            let p = entry.path();
            if p.is_dir() {
                let _ = fs::remove_dir_all(p);
            }
        }
    }
    Ok(true)
}

pub fn resolve_model_file(model_id: &str, relpath: &str) -> Option<PathBuf> {
    let spec = find_model_spec(model_id)?;
    let clean_rel = relpath.trim().trim_start_matches('/');
    if !is_valid_model_relpath(clean_rel) {
        return None;
    }
    let rel = format!("{}/{}", spec.id, clean_rel);
    let path = security::resolve_contained_path(&settings::get_transcriptions_dir(), &rel)?;
    if path.exists() && path.is_file() {
        Some(path)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_id_validation_allows_only_curated_whisper_models() {
        assert!(is_valid_model_id("whisper-tiny"));
        assert!(is_valid_model_id("whisper-base"));
        assert!(is_valid_model_id("whisper-small"));
        assert!(!is_valid_model_id("../etc"));
        assert!(!is_valid_model_id("whisper-large-v3"));
        assert!(!is_valid_model_id("custom/model"));
    }

    #[test]
    fn model_relpath_validation_blocks_traversal_and_unknown_files() {
        assert!(is_valid_model_relpath("config.json"));
        assert!(is_valid_model_relpath("merges.txt"));
        assert!(is_valid_model_relpath("onnx/encoder_model_quantized.onnx"));
        assert!(is_valid_model_relpath("onnx/decoder_model_merged_quantized.onnx"));
        assert!(is_valid_model_relpath("manifest.json"));
        assert!(!is_valid_model_relpath("../secret.json"));
        assert!(!is_valid_model_relpath("onnx\\encoder_model_quantized.onnx"));
        assert!(!is_valid_model_relpath("evil.html"));
        assert!(!is_valid_model_relpath("index.js"));
    }

    #[test]
    fn allowed_hf_host_restricts_to_huggingface_domains() {
        assert!(is_allowed_hf_host("huggingface.co"));
        assert!(is_allowed_hf_host("cdn-lfs.huggingface.co"));
        assert!(is_allowed_hf_host("hf.co"));
        assert!(is_allowed_hf_host("us.aws.cdn.hf.co"));
        assert!(!is_allowed_hf_host("evil.example"));
        assert!(!is_allowed_hf_host("fakehuggingface.co"));
        assert!(!is_allowed_hf_host("127.0.0.1"));
        assert!(parse_allowed_https_url("http://huggingface.co/file").is_err());
        assert!(parse_allowed_https_url("https://huggingface.co:8443/file").is_err());
        assert!(parse_allowed_https_url("https://evil.example/file").is_err());
    }
}
