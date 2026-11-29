use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use native_tls::{Protocol, TlsConnector};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use tauri::Emitter;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio_native_tls::TlsConnector as TokioTlsConnector;

use crate::{security, settings};

const MOZILLA_MODELS_URL: &str =
    "https://firefox.settings.services.mozilla.com/v1/buckets/main/collections/translations-models/records";
const MOZILLA_ATTACHMENTS_BASE: &str = "https://firefox-settings-attachments.cdn.mozilla.net/";
const ALLOWED_HOSTS: [&str; 2] = [
    "firefox.settings.services.mozilla.com",
    "firefox-settings-attachments.cdn.mozilla.net",
];
const CATALOG_CACHE_TTL_SECS: u64 = 24 * 60 * 60;
const MAX_CATALOG_BYTES: usize = 8 * 1024 * 1024;
const MAX_MODEL_FILE_BYTES: u64 = 128 * 1024 * 1024;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(60);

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

pub fn is_valid_lang_subtag(tag: &str) -> bool {
    if tag.is_empty() || tag.len() > 11 {
        return false;
    }
    let mut parts = tag.split('_');
    let Some(base) = parts.next() else {
        return false;
    };
    if !(2..=3).contains(&base.len()) || !base.bytes().all(|b| b.is_ascii_lowercase()) {
        return false;
    }
    if let Some(script) = parts.next() {
        if !(2..=4).contains(&script.len()) || !script.bytes().all(|b| b.is_ascii_lowercase()) {
            return false;
        }
    } else {
        return true;
    }
    parts.next().is_none()
}

pub fn is_valid_lang_pair(pair: &str) -> bool {
    if pair.is_empty() || pair.len() > 24 || pair.contains("..") || pair.contains('/') || pair.contains('\\') {
        return false;
    }
    let Some((from, to)) = pair.split_once('-') else {
        return false;
    };
    !to.contains('-') && is_valid_lang_subtag(from) && is_valid_lang_subtag(to)
}

pub fn is_valid_model_filename(name: &str) -> bool {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.len() > 128 || trimmed.starts_with('.') {
        return false;
    }
    if security::sanitize_single_name(trimmed, &[]).is_err() {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    lower.ends_with(".bin") || lower.ends_with(".spm") || lower.ends_with(".json")
}

pub fn is_allowed_mozilla_host(host: &str) -> bool {
    let lower = host.trim().to_ascii_lowercase();
    ALLOWED_HOSTS.iter().any(|allowed| *allowed == lower)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelFileEntry {
    pub file_type: String,
    pub name: String,
    pub location: String,
    pub size: u64,
    pub hash: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogPair {
    pub pair: String,
    pub from_lang: String,
    pub to_lang: String,
    pub version: String,
    pub total_bytes: u64,
    pub files: Vec<ModelFileEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CachedCatalog {
    fetched_at: u64,
    pairs: Vec<CatalogPair>,
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ParsedVersion {
    nums: Vec<u32>,
    is_stable: bool,
    pre_kind: u8,
    pre_num: u32,
}

impl ParsedVersion {
    fn parse(raw: &str) -> Self {
        let trimmed = raw.trim().to_ascii_lowercase();
        let mut split_idx = trimmed.len();
        for (i, ch) in trimmed.char_indices() {
            if !ch.is_ascii_digit() && ch != '.' {
                split_idx = i;
                break;
            }
        }
        let num_part = &trimmed[..split_idx];
        let suffix = &trimmed[split_idx..];
        let nums = num_part
            .split('.')
            .filter(|s| !s.is_empty())
            .map(|s| s.parse::<u32>().unwrap_or(0))
            .collect();

        let is_stable = suffix.is_empty();
        let (pre_kind, pre_num) = if suffix.is_empty() {
            (2, 0)
        } else if let Some(rest) = suffix.strip_prefix('b') {
            (1, rest.parse::<u32>().unwrap_or(0))
        } else if let Some(rest) = suffix.strip_prefix('a') {
            (0, rest.parse::<u32>().unwrap_or(0))
        } else {
            (0, 0)
        };

        Self {
            nums,
            is_stable,
            pre_kind,
            pre_num,
        }
    }
}

impl Ord for ParsedVersion {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        let max_len = self.nums.len().max(other.nums.len());
        for i in 0..max_len {
            let a = *self.nums.get(i).unwrap_or(&0);
            let b = *other.nums.get(i).unwrap_or(&0);
            match a.cmp(&b) {
                std::cmp::Ordering::Equal => continue,
                ord => return ord,
            }
        }
        self.is_stable
            .cmp(&other.is_stable)
            .then_with(|| self.pre_kind.cmp(&other.pre_kind))
            .then_with(|| self.pre_num.cmp(&other.pre_num))
    }
}

impl PartialOrd for ParsedVersion {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

pub fn pick_best_pairs_from_records(records: &[Value]) -> Vec<CatalogPair> {
    let mut grouped: HashMap<(String, String), HashMap<String, Vec<ModelFileEntry>>> = HashMap::new();

    for rec in records {
        let Some(from_lang) = rec.get("fromLang").and_then(Value::as_str).map(|s| s.trim().to_ascii_lowercase()) else {
            continue;
        };
        let Some(to_lang) = rec.get("toLang").and_then(Value::as_str).map(|s| s.trim().to_ascii_lowercase()) else {
            continue;
        };
        let Some(version) = rec.get("version").and_then(Value::as_str).map(|s| s.trim().to_string()) else {
            continue;
        };
        let Some(file_type) = rec.get("fileType").and_then(Value::as_str).map(|s| s.trim().to_ascii_lowercase()) else {
            continue;
        };
        if !matches!(file_type.as_str(), "model" | "lex" | "vocab" | "srcvocab" | "trgvocab") {
            continue;
        }
        let Some(name_raw) = rec.get("name").and_then(Value::as_str) else {
            continue;
        };
        if !is_valid_model_filename(name_raw) {
            continue;
        }
        let pair_key = format!("{}-{}", from_lang, to_lang);
        if !is_valid_lang_pair(&pair_key) {
            continue;
        }
        let Some(att) = rec.get("attachment").and_then(Value::as_object) else {
            continue;
        };
        let Some(location) = att.get("location").and_then(Value::as_str).map(|s| s.trim().trim_start_matches('/').to_string()) else {
            continue;
        };
        if location.is_empty() || location.contains("..") {
            continue;
        }
        let size = att.get("size").and_then(Value::as_u64).unwrap_or(0);
        let hash = att
            .get("hash")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();

        grouped
            .entry((from_lang, to_lang))
            .or_default()
            .entry(version)
            .or_default()
            .push(ModelFileEntry {
                file_type,
                name: name_raw.trim().to_string(),
                location,
                size,
                hash,
            });
    }

    let mut pairs = Vec::new();
    for ((from_lang, to_lang), versions_map) in grouped {
        let mut best: Option<(ParsedVersion, String, Vec<ModelFileEntry>)> = None;
        for (version, files) in versions_map {
            let has_model = files.iter().any(|f| f.file_type == "model");
            let has_vocab = files.iter().any(|f| f.file_type == "vocab")
                || (files.iter().any(|f| f.file_type == "srcvocab")
                    && files.iter().any(|f| f.file_type == "trgvocab"));
            if !has_model || !has_vocab {
                continue;
            }
            let parsed = ParsedVersion::parse(&version);
            let replace = match &best {
                None => true,
                Some((cur_ver, _, _)) => parsed > *cur_ver,
            };
            if replace {
                best = Some((parsed, version, files));
            }
        }
        if let Some((_, version, mut files)) = best {
            files.sort_by(|a, b| a.file_type.cmp(&b.file_type).then_with(|| a.name.cmp(&b.name)));
            let total_bytes = files.iter().map(|f| f.size).sum();
            pairs.push(CatalogPair {
                pair: format!("{}-{}", from_lang, to_lang),
                from_lang,
                to_lang,
                version,
                total_bytes,
                files,
            });
        }
    }

    pairs.sort_by(|a, b| a.pair.cmp(&b.pair));
    pairs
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
    if !is_allowed_mozilla_host(host) {
        return Err(format!("Blocked non-Mozilla host: {}", host));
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

enum DownloadSink<'a> {
    Memory(&'a mut Vec<u8>, usize),
    File(&'a mut File, &'a mut Sha256, u64),
}

async fn read_chunked_body<'a, R: AsyncBufReadExt + Unpin>(
    reader: &mut R,
    sink: &mut DownloadSink<'a>,
    mut on_bytes: impl FnMut(u64),
) -> Result<(), String> {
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
            // Drain trailer lines up to CRLF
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
            write_sink_bytes(sink, &buf[..to_read], received)?;
            on_bytes(received);
            remaining -= to_read;
        }

        let mut crlf = [0u8; 2];
        reader.read_exact(&mut crlf).await.map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn write_sink_bytes(sink: &mut DownloadSink<'_>, data: &[u8], total_received: u64) -> Result<(), String> {
    match sink {
        DownloadSink::Memory(vec, max_bytes) => {
            if total_received as usize > *max_bytes {
                return Err("Response exceeded maximum allowed size".to_string());
            }
            vec.extend_from_slice(data);
        }
        DownloadSink::File(file, hasher, max_bytes) => {
            if total_received > *max_bytes {
                return Err("Model file exceeded maximum allowed size".to_string());
            }
            file.write_all(data).map_err(|e| format!("Disk write error: {}", e))?;
            hasher.update(data);
        }
    }
    Ok(())
}

async fn https_get_into_sink(
    initial_url: &str,
    mut sink: DownloadSink<'_>,
    mut on_progress: impl FnMut(u64, u64),
) -> Result<(), String> {
    let mut current_url = initial_url.to_string();
    let tls_connector = build_verified_tls()?;

    for _redirect in 0..=4 {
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

        let total_hint = content_length.unwrap_or(0);

        if is_chunked {
            read_chunked_body(&mut reader, &mut sink, |received| on_progress(received, total_hint)).await?;
        } else if let Some(expected_len) = content_length {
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
                write_sink_bytes(&mut sink, &buf[..n], received)?;
                on_progress(received, expected_len);
            }
        } else {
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
                write_sink_bytes(&mut sink, &buf[..n], received)?;
                on_progress(received, 0);
            }
        }

        return Ok(());
    }

    Err("Too many HTTP redirects".to_string())
}

fn dir_size_bytes(dir: &std::path::Path) -> u64 {
    let mut total = 0u64;
    if let Ok(rd) = fs::read_dir(dir) {
        for entry in rd.flatten() {
            let path = entry.path();
            if path.is_file() {
                if let Ok(meta) = entry.metadata() {
                    total = total.saturating_add(meta.len());
                }
            }
        }
    }
    total
}

fn is_pair_installed(pair: &str) -> Option<(String, u64)> {
    if !is_valid_lang_pair(pair) {
        return None;
    }
    let dir = security::resolve_contained_path(&settings::get_translations_dir(), pair)?;
    let manifest_path = dir.join("manifest.json");
    if !manifest_path.exists() {
        return None;
    }
    let raw = fs::read_to_string(&manifest_path).ok()?;
    let val: Value = serde_json::from_str(&raw).ok()?;
    let version = val.get("version").and_then(Value::as_str)?.to_string();
    let files = val.get("files").and_then(Value::as_array)?;
    if files.is_empty() {
        return None;
    }
    for entry in files {
        let name = entry.get("name").and_then(Value::as_str)?;
        if !is_valid_model_filename(name) || !dir.join(name).is_file() {
            return None;
        }
    }
    Some((version, dir_size_bytes(&dir)))
}

fn default_translator_settings() -> Value {
    serde_json::json!({
        "enabled": true,
        "provider": "auto",
        "idleUnloadMinutes": 2.5,
        "translateMessages": true,
        "translateChats": true,
        "sourceLanguage": "auto",
        "targetLanguage": ""
    })
}

pub fn get_settings() -> Value {
    let s = settings::read_settings();
    let mut base = default_translator_settings();
    if let Some(existing) = s.get("translatorSettings").and_then(Value::as_object) {
        if let Some(obj) = base.as_object_mut() {
            for (k, v) in existing {
                obj.insert(k.clone(), v.clone());
            }
        }
    }
    base
}

pub fn set_settings(next: Value) -> Result<Value, String> {
    let mut normalized = get_settings();
    if let (Some(dst), Some(src)) = (normalized.as_object_mut(), next.as_object()) {
        if let Some(v) = src.get("enabled").and_then(Value::as_bool) {
            dst.insert("enabled".to_string(), Value::Bool(v));
        }
        if let Some(p) = src.get("provider").and_then(Value::as_str) {
            if matches!(p, "auto" | "bergamot" | "webview2" | "telegram") {
                dst.insert("provider".to_string(), Value::String(p.to_string()));
            }
        }
        if let Some(m) = src.get("idleUnloadMinutes").and_then(Value::as_f64) {
            if m.is_finite() {
                let clamped = m.clamp(0.5, 60.0);
                dst.insert("idleUnloadMinutes".to_string(), serde_json::json!(clamped));
            }
        }
        if let Some(v) = src.get("translateMessages").and_then(Value::as_bool) {
            dst.insert("translateMessages".to_string(), Value::Bool(v));
        }
        if let Some(v) = src.get("translateChats").and_then(Value::as_bool) {
            dst.insert("translateChats".to_string(), Value::Bool(v));
        }
        if let Some(s_lang) = src.get("sourceLanguage").and_then(Value::as_str) {
            let trimmed = s_lang.trim().to_ascii_lowercase();
            if trimmed == "auto" || is_valid_lang_subtag(&trimmed) {
                dst.insert("sourceLanguage".to_string(), Value::String(trimmed));
            }
        }
        if let Some(t_lang) = src.get("targetLanguage").and_then(Value::as_str) {
            let trimmed = t_lang.trim().to_ascii_lowercase();
            if trimmed.is_empty() || is_valid_lang_subtag(&trimmed) {
                dst.insert("targetLanguage".to_string(), Value::String(trimmed));
            }
        }
    }

    let mut all = settings::read_settings();
    if let Some(obj) = all.as_object_mut() {
        obj.insert("translatorSettings".to_string(), normalized.clone());
        settings::write_settings(&all)?;
    }
    Ok(normalized)
}

async fn load_or_fetch_catalog(force_refresh: bool) -> Result<Vec<CatalogPair>, String> {
    let cache_path = settings::get_translations_dir().join("catalog.json");
    let now = now_secs();

    let cached_opt = fs::read_to_string(&cache_path)
        .ok()
        .and_then(|raw| serde_json::from_str::<CachedCatalog>(&raw).ok());

    if !force_refresh {
        if let Some(ref cached) = cached_opt {
            if now.saturating_sub(cached.fetched_at) < CATALOG_CACHE_TTL_SECS && !cached.pairs.is_empty() {
                return Ok(cached.pairs.clone());
            }
        }
    }

    let mut body = Vec::new();
    let fetch_res = https_get_into_sink(
        MOZILLA_MODELS_URL,
        DownloadSink::Memory(&mut body, MAX_CATALOG_BYTES),
        |_, _| {},
    )
    .await;

    match fetch_res {
        Ok(()) => {
            let parsed: Value = serde_json::from_slice(&body)
                .map_err(|e| format!("Invalid catalog JSON: {}", e))?;
            let records = parsed
                .get("data")
                .and_then(Value::as_array)
                .ok_or_else(|| "Mozilla catalog missing data array".to_string())?;
            let pairs = pick_best_pairs_from_records(records);
            if pairs.is_empty() {
                return Err("Mozilla catalog returned 0 valid pairs".to_string());
            }
            let cached = CachedCatalog {
                fetched_at: now,
                pairs: pairs.clone(),
            };
            if let Ok(json_text) = serde_json::to_string_pretty(&cached) {
                let _ = fs::write(&cache_path, json_text);
            }
            Ok(pairs)
        }
        Err(err) => {
            if let Some(cached) = cached_opt {
                if !cached.pairs.is_empty() {
                    return Ok(cached.pairs);
                }
            }
            Err(err)
        }
    }
}

pub async fn get_catalog(force_refresh: bool) -> Result<Value, String> {
    let pairs = load_or_fetch_catalog(force_refresh).await?;
    let items: Vec<Value> = pairs
        .into_iter()
        .map(|p| {
            let installed_info = is_pair_installed(&p.pair);
            serde_json::json!({
                "pair": p.pair,
                "fromLang": p.from_lang,
                "toLang": p.to_lang,
                "version": p.version,
                "totalBytes": p.total_bytes,
                "fileCount": p.files.len(),
                "installed": installed_info.is_some(),
                "installedVersion": installed_info.as_ref().map(|(v, _)| v.clone()),
                "installedBytes": installed_info.as_ref().map(|(_, b)| *b).unwrap_or(0),
            })
        })
        .collect();
    Ok(Value::Array(items))
}

pub fn list_installed() -> Value {
    let dir = settings::get_translations_dir();
    let mut pairs = Vec::new();
    let mut total_bytes = 0u64;

    if let Ok(rd) = fs::read_dir(&dir) {
        for entry in rd.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            if let Some((version, bytes)) = is_pair_installed(name) {
                total_bytes = total_bytes.saturating_add(bytes);
                pairs.push(serde_json::json!({
                    "pair": name,
                    "version": version,
                    "bytes": bytes
                }));
            }
        }
    }

    pairs.sort_by(|a, b| {
        a.get("pair")
            .and_then(Value::as_str)
            .cmp(&b.get("pair").and_then(Value::as_str))
    });

    serde_json::json!({
        "pairs": pairs,
        "totalBytes": total_bytes
    })
}

pub async fn download_pair(app: &tauri::AppHandle, pair: &str) -> Result<Value, String> {
    let clean_pair = pair.trim().to_ascii_lowercase();
    if !is_valid_lang_pair(&clean_pair) {
        return Err("Invalid language pair".to_string());
    }

    {
        let mut active = active_downloads().lock().map_err(|_| "Lock error".to_string())?;
        if active.contains(&clean_pair) {
            return Err("Download already in progress for this pair".to_string());
        }
        active.insert(clean_pair.clone());
    }
    let _guard = DownloadGuard(clean_pair.clone());

    let catalog = load_or_fetch_catalog(false).await?;
    let entry = catalog
        .into_iter()
        .find(|p| p.pair == clean_pair)
        .ok_or_else(|| format!("Language pair {} not found in Mozilla catalog", clean_pair))?;

    let target_dir = security::resolve_contained_path(&settings::get_translations_dir(), &clean_pair)
        .ok_or_else(|| "Invalid target directory".to_string())?;
    fs::create_dir_all(&target_dir).map_err(|e| format!("Failed to create dir: {}", e))?;

    let total_all_bytes = entry.total_bytes.max(1);
    let mut completed_before: u64 = 0;

    for file_entry in &entry.files {
        if !is_valid_model_filename(&file_entry.name) {
            return Err(format!("Unsafe model filename: {}", file_entry.name));
        }
        let final_path = security::resolve_contained_path(&target_dir, &file_entry.name)
            .ok_or_else(|| "Path escape rejected".to_string())?;
        let tmp_path = target_dir.join(format!("{}.tmp", file_entry.name));

        let url = format!("{}{}", MOZILLA_ATTACHMENTS_BASE, file_entry.location);
        let mut file = File::create(&tmp_path).map_err(|e| format!("Temp file error: {}", e))?;
        let mut hasher = Sha256::new();
        let mut last_emit_pct: u64 = 999;

        let pair_clone = clean_pair.clone();
        let file_name_clone = file_entry.name.clone();
        let dl_res = https_get_into_sink(
            &url,
            DownloadSink::File(&mut file, &mut hasher, MAX_MODEL_FILE_BYTES),
            |file_loaded, _file_total| {
                let aggregate = completed_before.saturating_add(file_loaded).min(total_all_bytes);
                let pct = ((aggregate * 100) / total_all_bytes).min(99);
                if pct != last_emit_pct {
                    last_emit_pct = pct;
                    let _ = app.emit(
                        "ethernet:translator-download-progress",
                        serde_json::json!({
                            "pair": pair_clone,
                            "file": file_name_clone,
                            "loaded": aggregate,
                            "total": total_all_bytes,
                            "percent": pct
                        }),
                    );
                }
            },
        )
        .await;

        drop(file);
        if let Err(err) = dl_res {
            let _ = fs::remove_file(&tmp_path);
            return Err(err);
        }

        if !file_entry.hash.is_empty() {
            let actual_hash = hex::encode(hasher.finalize());
            if actual_hash != file_entry.hash {
                let _ = fs::remove_file(&tmp_path);
                return Err(format!(
                    "SHA-256 verification failed for {}: expected {}, got {}",
                    file_entry.name, file_entry.hash, actual_hash
                ));
            }
        }

        fs::rename(&tmp_path, &final_path).map_err(|e| {
            let _ = fs::remove_file(&tmp_path);
            format!("Failed to finalize {}: {}", file_entry.name, e)
        })?;

        completed_before = completed_before.saturating_add(file_entry.size);
    }

    let manifest = serde_json::json!({
        "pair": entry.pair,
        "fromLang": entry.from_lang,
        "toLang": entry.to_lang,
        "version": entry.version,
        "files": entry.files.iter().map(|f| serde_json::json!({
            "fileType": f.file_type,
            "name": f.name,
            "size": f.size,
            "hash": f.hash
        })).collect::<Vec<_>>()
    });
    let manifest_bytes = serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?;
    fs::write(target_dir.join("manifest.json"), manifest_bytes)
        .map_err(|e| format!("Failed to write manifest: {}", e))?;

    let _ = app.emit(
        "ethernet:translator-download-progress",
        serde_json::json!({
            "pair": clean_pair,
            "file": "",
            "loaded": total_all_bytes,
            "total": total_all_bytes,
            "percent": 100
        }),
    );

    Ok(serde_json::json!({
        "pair": clean_pair,
        "version": entry.version,
        "bytes": dir_size_bytes(&target_dir)
    }))
}

pub fn delete_pair(pair: &str) -> Result<bool, String> {
    let clean_pair = pair.trim().to_ascii_lowercase();
    if !is_valid_lang_pair(&clean_pair) {
        return Err("Invalid language pair".to_string());
    }
    let dir = security::resolve_contained_path(&settings::get_translations_dir(), &clean_pair)
        .ok_or_else(|| "Invalid directory".to_string())?;
    if dir.exists() && dir.is_dir() {
        fs::remove_dir_all(&dir).map_err(|e| format!("Delete error: {}", e))?;
    }
    Ok(true)
}

pub fn clear_all() -> Result<bool, String> {
    let dir = settings::get_translations_dir();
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

pub fn resolve_model_file(pair: &str, filename: &str) -> Option<PathBuf> {
    if !is_valid_lang_pair(pair) || !is_valid_model_filename(filename) {
        return None;
    }
    let rel = format!("{}/{}", pair, filename);
    let path = security::resolve_contained_path(&settings::get_translations_dir(), &rel)?;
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
    fn lang_pair_validation_blocks_traversal_and_invalid_chars() {
        assert!(is_valid_lang_pair("en-ru"));
        assert!(is_valid_lang_pair("ru-en"));
        assert!(is_valid_lang_pair("zh_hant-en"));
        assert!(!is_valid_lang_pair("../etc"));
        assert!(!is_valid_lang_pair("en-ru/sub"));
        assert!(!is_valid_lang_pair("EN-RU"));
        assert!(!is_valid_lang_pair("en"));
        assert!(!is_valid_lang_pair("en-ru-de"));
    }

    #[test]
    fn model_filename_validation_restricts_extensions() {
        assert!(is_valid_model_filename("model.enru.intgemm.alphas.bin"));
        assert!(is_valid_model_filename("vocab.enru.spm"));
        assert!(is_valid_model_filename("manifest.json"));
        assert!(!is_valid_model_filename("evil.html"));
        assert!(!is_valid_model_filename("index.js"));
        assert!(!is_valid_model_filename("../secret.bin"));
    }

    #[test]
    fn catalog_version_selector_prefers_latest_stable_release() {
        let records = vec![
            serde_json::json!({
                "fromLang": "en", "toLang": "ru", "version": "2.1a1",
                "fileType": "model", "name": "model.enru.intgemm.alphas.bin",
                "attachment": { "location": "a/m.bin", "size": 100, "hash": "aa" }
            }),
            serde_json::json!({
                "fromLang": "en", "toLang": "ru", "version": "2.1a1",
                "fileType": "vocab", "name": "vocab.enru.spm",
                "attachment": { "location": "a/v.spm", "size": 50, "hash": "bb" }
            }),
            serde_json::json!({
                "fromLang": "en", "toLang": "ru", "version": "2.0",
                "fileType": "model", "name": "model.enru.intgemm.alphas.bin",
                "attachment": { "location": "b/m.bin", "size": 100, "hash": "cc" }
            }),
            serde_json::json!({
                "fromLang": "en", "toLang": "ru", "version": "2.0",
                "fileType": "vocab", "name": "vocab.enru.spm",
                "attachment": { "location": "b/v.spm", "size": 50, "hash": "dd" }
            }),
            serde_json::json!({
                "fromLang": "en", "toLang": "ru", "version": "2.1",
                "fileType": "model", "name": "model.enru.intgemm.alphas.bin",
                "attachment": { "location": "c/m.bin", "size": 100, "hash": "ee" }
            }),
            serde_json::json!({
                "fromLang": "en", "toLang": "ru", "version": "2.1",
                "fileType": "vocab", "name": "vocab.enru.spm",
                "attachment": { "location": "c/v.spm", "size": 50, "hash": "ff" }
            }),
        ];
        let picked = pick_best_pairs_from_records(&records);
        assert_eq!(picked.len(), 1);
        assert_eq!(picked[0].pair, "en-ru");
        assert_eq!(picked[0].version, "2.1");

        // Also ensure 2.0 beats 2.1a1? Wait: 2.1a1 is higher minor prerelease, 2.1 beats both; check stable vs prerelease same version:
        assert!(ParsedVersion::parse("2.1") > ParsedVersion::parse("2.1a1"));
        assert!(ParsedVersion::parse("2.1b1") > ParsedVersion::parse("2.1a1"));
    }

    #[test]
    fn allowed_host_check_blocks_non_mozilla_hosts() {
        assert!(is_allowed_mozilla_host("firefox.settings.services.mozilla.com"));
        assert!(is_allowed_mozilla_host("firefox-settings-attachments.cdn.mozilla.net"));
        assert!(!is_allowed_mozilla_host("evil.example"));
        assert!(!is_allowed_mozilla_host("127.0.0.1"));
        assert!(parse_allowed_https_url("http://firefox.settings.services.mozilla.com/v1/").is_err());
        assert!(parse_allowed_https_url("https://evil.example/file.bin").is_err());
    }
}
