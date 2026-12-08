use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::sync::OnceLock;
use rand::RngCore;
use tauri::http::{header, Request, Response, StatusCode};
use crate::{security, settings};

const WALLPAPER_OPEN_RANGE_CHUNK_BYTES: u64 = 2 * 1024 * 1024;
const PREFERRED_LOCAL_HTTP_PORT: u16 = 17489;
const MAX_HTTP_CONNS: usize = 64;

static LOCAL_HTTP_PORT: OnceLock<u16> = OnceLock::new();
static LOCAL_SESSION_TOKEN: OnceLock<String> = OnceLock::new();

fn generate_session_token() -> String {
    let mut bytes = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    hex::encode(bytes)
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

pub fn http_server_port() -> Option<u16> {
    LOCAL_HTTP_PORT.get().copied()
}

pub fn app_url(path: &str) -> String {
    let clean = if path.starts_with('/') {
        path.to_string()
    } else {
        format!("/{}", path)
    };
    if let Some(port) = http_server_port() {
        format!("http://127.0.0.1:{}{}", port, clean)
    } else {
        format!("app://localhost{}", clean)
    }
}

pub fn app_bootstrap_url(path: &str) -> String {
    let clean = if path.starts_with('/') {
        path.to_string()
    } else {
        format!("/{}", path)
    };
    if let (Some(port), Some(token)) = (http_server_port(), LOCAL_SESSION_TOKEN.get()) {
        format!("http://127.0.0.1:{}/__eth/{}{}", port, token, clean)
    } else {
        format!("app://localhost{}", clean)
    }
}

fn strip_token_prefix<'a>(raw_target: &'a str, expected_token: &str) -> Option<&'a str> {
    let rest = raw_target.strip_prefix("/__eth/")?;
    let (cand_token, _) = rest.split_once('/')?;
    if constant_time_eq(cand_token.as_bytes(), expected_token.as_bytes()) {
        Some(&rest[cand_token.len()..])
    } else {
        None
    }
}

pub fn strip_session_path_prefix(path: &str) -> Option<&str> {
    let token = LOCAL_SESSION_TOKEN.get()?;
    strip_token_prefix(path, token)
}

fn sanitize_log_path(raw_target: &str) -> String {
    let path_only = raw_target.split('?').next().unwrap_or(raw_target);
    if let Some(rest) = path_only.strip_prefix("/__eth/") {
        if let Some((_, tail)) = rest.split_once('/') {
            return format!("/__eth/<redacted>/{}", tail);
        }
        return "/__eth/<redacted>".to_string();
    }
    path_only.to_string()
}

pub fn ensure_http_server_started() -> Option<u16> {
    if let Some(&port) = LOCAL_HTTP_PORT.get() {
        return Some(port);
    }

    let std_listener = match std::net::TcpListener::bind(("127.0.0.1", PREFERRED_LOCAL_HTTP_PORT)) {
        Ok(l) => l,
        Err(e) => {
            eprintln!(
                "[ethernet] failed to bind 127.0.0.1:{}: {} (falling back to app://)",
                PREFERRED_LOCAL_HTTP_PORT, e
            );
            return None;
        }
    };
    let port = std_listener.local_addr().ok()?.port();
    std_listener.set_nonblocking(true).ok()?;

    let token = LOCAL_SESSION_TOKEN
        .get_or_init(generate_session_token)
        .clone();

    if LOCAL_HTTP_PORT.set(port).is_err() {
        return LOCAL_HTTP_PORT.get().copied();
    }

    eprintln!("[ethernet] local HTTP app server listening on http://127.0.0.1:{}", port);

    std::thread::spawn(move || {
        let Ok(rt) = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
        else {
            return;
        };
        rt.block_on(async move {
            let Ok(listener) = tokio::net::TcpListener::from_std(std_listener) else {
                return;
            };
            let sem = std::sync::Arc::new(tokio::sync::Semaphore::new(MAX_HTTP_CONNS));
            loop {
                let Ok((stream, peer)) = listener.accept().await else {
                    continue;
                };
                if !peer.ip().is_loopback() {
                    drop(stream);
                    continue;
                }
                let Ok(permit) = sem.clone().try_acquire_owned() else {
                    drop(stream);
                    continue;
                };
                let conn_token = token.clone();
                tokio::spawn(async move {
                    let _permit = permit;
                    let _ = handle_http_connection(stream, port, &conn_token).await;
                });
            }
        });
    });

    Some(port)
}

fn is_bootstrap_html_path(path_only: &str) -> bool {
    matches!(
        path_only,
        "/" | "/index.html" | "/ethernet/tray-menu.html" | "/ethernet/notifications.html"
    )
}

fn extract_auth_query_param(raw_target: &str) -> (String, Option<String>) {
    let Some((path_only, query)) = raw_target.split_once('?') else {
        return (raw_target.to_string(), None);
    };
    let mut found_token: Option<String> = None;
    let mut kept_params: Vec<&str> = Vec::new();
    for pair in query.split('&') {
        if let Some(val) = pair.strip_prefix("__eth_auth=") {
            found_token = Some(val.to_string());
        } else if !pair.is_empty() {
            kept_params.push(pair);
        }
    }
    let clean_target = if kept_params.is_empty() {
        path_only.to_string()
    } else {
        format!("{}?{}", path_only, kept_params.join("&"))
    };
    (clean_target, found_token)
}

async fn send_forbidden_and_close(stream: &mut tokio::net::TcpStream) -> Result<(), String> {
    use tokio::io::AsyncWriteExt;
    let resp = b"HTTP/1.1 403 Forbidden\r\nContent-Type: text/plain\r\nContent-Length: 9\r\nConnection: close\r\n\r\nForbidden";
    let _ = stream.write_all(resp).await;
    let _ = stream.flush().await;
    Ok(())
}

async fn handle_http_connection(
    mut stream: tokio::net::TcpStream,
    port: u16,
    expected_token: &str,
) -> Result<(), String> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let _ = stream.set_nodelay(true);
    let mut header_buf = Vec::with_capacity(4096);
    let mut byte = [0u8; 1];

    while header_buf.len() < 32768 {
        let n = tokio::time::timeout(std::time::Duration::from_secs(10), stream.read(&mut byte))
            .await
            .map_err(|_| "timeout".to_string())?
            .map_err(|e| e.to_string())?;
        if n == 0 {
            return Ok(());
        }
        header_buf.push(byte[0]);
        if header_buf.ends_with(b"\r\n\r\n") {
            break;
        }
    }

    let header_str = String::from_utf8_lossy(&header_buf);
    let mut lines = header_str.split("\r\n");
    let req_line = lines.next().unwrap_or("");
    let mut parts = req_line.split_whitespace();
    let method_str = parts.next().unwrap_or("GET");
    let raw_target = parts.next().unwrap_or("/");
    let is_head = method_str.eq_ignore_ascii_case("HEAD");
    let is_get = method_str.eq_ignore_ascii_case("GET");

    let expected_host = format!("127.0.0.1:{}", port);
    let mut host_valid = false;
    let mut cookie_valid = false;
    let mut content_length: usize = 0;
    let mut parsed_headers: Vec<(String, String)> = Vec::new();

    for line in lines {
        if line.is_empty() {
            break;
        }
        if let Some((k, v)) = line.split_once(':') {
            let k_trim = k.trim();
            let v_trim = v.trim();
            if k_trim.eq_ignore_ascii_case("host") {
                host_valid = v_trim.eq_ignore_ascii_case(&expected_host);
            } else if k_trim.eq_ignore_ascii_case("cookie") {
                for segment in v_trim.split(';') {
                    if let Some(val) = segment.trim().strip_prefix("__eth_sess=") {
                        if constant_time_eq(val.as_bytes(), expected_token.as_bytes()) {
                            cookie_valid = true;
                        }
                    }
                }
            } else if k_trim.eq_ignore_ascii_case("content-length") {
                content_length = v_trim.parse::<usize>().unwrap_or(0).min(16 * 1024 * 1024);
            }
            parsed_headers.push((k_trim.to_string(), v_trim.to_string()));
        }
    }

    if !host_valid {
        eprintln!("[ethernet][http] 403 bad_host path={}", sanitize_log_path(raw_target));
        return send_forbidden_and_close(&mut stream).await;
    }

    let (target_after_prefix, path_token_valid) = match strip_token_prefix(raw_target, expected_token) {
        Some(stripped) => (stripped, true),
        None => (raw_target, false),
    };
    let (clean_target, query_token) = extract_auth_query_param(target_after_prefix);
    let path_only = clean_target.split('?').next().unwrap_or(&clean_target);
    let bootstrap_valid = (is_get || is_head)
        && is_bootstrap_html_path(path_only)
        && query_token
            .as_deref()
            .map(|t| constant_time_eq(t.as_bytes(), expected_token.as_bytes()))
            .unwrap_or(false);

    if !path_token_valid && !cookie_valid && !bootstrap_valid {
        eprintln!(
            "[ethernet][http] 403 missing_auth method={} path={}",
            method_str,
            sanitize_log_path(raw_target)
        );
        return send_forbidden_and_close(&mut stream).await;
    }

    let mut req_builder = Request::builder()
        .method(if is_head { "GET" } else { method_str })
        .uri(format!("http://127.0.0.1:{}{}", port, clean_target));

    for (k_trim, v_trim) in parsed_headers {
        req_builder = req_builder.header(k_trim.as_str(), v_trim.as_str());
    }

    let mut body = vec![0u8; content_length];
    if content_length > 0 {
        stream.read_exact(&mut body).await.map_err(|e| e.to_string())?;
    }

    let req = req_builder.body(body).map_err(|e| e.to_string())?;
    let resp = tokio::task::spawn_blocking(move || handle_app_request(req))
        .await
        .map_err(|e| e.to_string())?;

    let status = resp.status();
    let code = status.as_u16();
    if code >= 400 {
        eprintln!("[ethernet][http] {} {} -> {}", method_str, path_only, code);
    } else if matches!(path_only, "/ethernet/bridge.js" | "/ethernet/loader.js" | "/compatTest.js")
        || path_only.starts_with("/assets/index-")
    {
        eprintln!("[ethernet][http] {} {}", code, path_only);
    }

    let reason = status.canonical_reason().unwrap_or("OK");
    let mut out = format!("HTTP/1.1 {} {}\r\n", status.as_u16(), reason);
    let resp_body = resp.body();
    let mut has_content_length = false;
    for (name, val) in resp.headers() {
        let name_str = name.as_str();
        if name_str.eq_ignore_ascii_case("connection") || name_str.eq_ignore_ascii_case("transfer-encoding") {
            continue;
        }
        if name_str.eq_ignore_ascii_case("content-length") {
            has_content_length = true;
        }
        if let Ok(v) = val.to_str() {
            out.push_str(&format!("{}: {}\r\n", name_str, v));
        }
    }
    if path_token_valid || bootstrap_valid {
        out.push_str(&format!(
            "Set-Cookie: __eth_sess={}; Path=/; HttpOnly; SameSite=Lax\r\n",
            expected_token
        ));
    }
    if !has_content_length {
        out.push_str(&format!("Content-Length: {}\r\n", resp_body.len()));
    }
    out.push_str("Connection: close\r\n\r\n");

    stream.write_all(out.as_bytes()).await.map_err(|e| e.to_string())?;
    if !is_head && !resp_body.is_empty() {
        stream.write_all(resp_body).await.map_err(|e| e.to_string())?;
    }
    let _ = stream.flush().await;
    Ok(())
}

fn parse_byte_range(range_header: &str, total_len: u64, max_open_chunk: u64) -> Option<(u64, u64)> {
    if total_len == 0 || max_open_chunk == 0 {
        return None;
    }
    let range_val = range_header.trim().strip_prefix("bytes=")?;
    let (start_str, end_str) = range_val.split_once('-')?;
    let start = start_str.trim().parse::<u64>().ok()?;
    if start >= total_len {
        return None;
    }
    let end_trimmed = end_str.trim();
    let raw_end = if !end_trimmed.is_empty() {
        end_trimmed.parse::<u64>().ok()?
    } else {
        start.saturating_add(max_open_chunk.saturating_sub(1))
    };
    let end = raw_end.min(total_len - 1);
    if start <= end {
        Some((start, end))
    } else {
        None
    }
}

fn is_allowed_origin(request: &Request<Vec<u8>>) -> bool {
    let Some(origin) = request.headers().get("origin").and_then(|h| h.to_str().ok()) else {
        return true;
    };
    let lower = origin.trim().to_ascii_lowercase();
    if lower == "app://localhost"
        || lower == "http://app.localhost"
        || lower == "https://app.localhost"
    {
        return true;
    }
    if let Some(port) = http_server_port() {
        if lower == format!("http://127.0.0.1:{}", port) {
            return true;
        }
    }
    false
}

fn is_cross_site_request(request: &Request<Vec<u8>>) -> bool {
    request
        .headers()
        .get("sec-fetch-site")
        .and_then(|h| h.to_str().ok())
        .map(|v| v.trim().eq_ignore_ascii_case("cross-site"))
        .unwrap_or(false)
}

fn is_subframe_request(request: &Request<Vec<u8>>) -> bool {
    request
        .headers()
        .get("sec-fetch-dest")
        .and_then(|h| h.to_str().ok())
        .map(|v| {
            matches!(
                v.trim().to_ascii_lowercase().as_str(),
                "iframe" | "frame" | "fencedframe" | "embed" | "object"
            )
        })
        .unwrap_or(false)
}

fn harden_response(mut resp: Response<Vec<u8>>) -> Response<Vec<u8>> {
    use tauri::http::header::{HeaderName, HeaderValue};
    let headers = resp.headers_mut();
    headers
        .entry(HeaderName::from_static("cross-origin-resource-policy"))
        .or_insert_with(|| HeaderValue::from_static("same-origin"));
    headers
        .entry(HeaderName::from_static("x-content-type-options"))
        .or_insert_with(|| HeaderValue::from_static("nosniff"));
    headers
        .entry(HeaderName::from_static("x-frame-options"))
        .or_insert_with(|| HeaderValue::from_static("DENY"));
    headers
        .entry(HeaderName::from_static("referrer-policy"))
        .or_insert_with(|| HeaderValue::from_static("no-referrer"));
    resp
}

fn url_decode_path(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (
                (bytes[i + 1] as char).to_digit(16),
                (bytes[i + 2] as char).to_digit(16),
            ) {
                out.push(((hi << 4) | lo) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn sanitize_extracted_wallpaper(val: &serde_json::Value) -> Option<serde_json::Value> {
    if val.is_null() {
        return None;
    }
    let file_raw = val.get("file").and_then(|f| f.as_str())?.trim();
    if file_raw.is_empty() {
        return None;
    }
    let lower = file_raw.to_ascii_lowercase();
    if security::is_valid_css_color(file_raw) {
        return Some(serde_json::json!({
            "file": file_raw,
            "kind": "color",
            "slug": "color"
        }));
    }
    if lower.starts_with("data:") {
        if crate::commands::is_safe_wallpaper_data_uri(file_raw) {
            let kind = if lower.starts_with("data:video/") { "video" } else { "image" };
            return Some(serde_json::json!({
                "file": file_raw,
                "kind": kind,
                "slug": "custom-bg"
            }));
        }
        return None;
    }
    let trimmed_wp = file_raw
        .strip_prefix("/ethernet/wallpapers/")
        .or_else(|| file_raw.strip_prefix("/hermes/wallpapers/"))
        .unwrap_or(file_raw);
    if let Ok(clean_file) = security::sanitize_single_name(trimmed_wp, &[]) {
        if crate::commands::is_allowed_wallpaper_ext(&clean_file) {
            let kind = if clean_file.to_ascii_lowercase().ends_with(".mp4")
                || clean_file.to_ascii_lowercase().ends_with(".webm")
            {
                "video"
            } else {
                "image"
            };
            return Some(serde_json::json!({
                "file": clean_file,
                "kind": kind,
                "slug": val.get("slug").and_then(|s| s.as_str()).unwrap_or("custom-bg")
            }));
        }
    }
    None
}

pub fn handle_app_request(request: Request<Vec<u8>>) -> Response<Vec<u8>> {
    harden_response(handle_app_request_inner(request))
}

fn handle_app_request_inner(request: Request<Vec<u8>>) -> Response<Vec<u8>> {
    let uri = request.uri();
    let raw_path = uri.path();
    let path = if raw_path.is_empty() || raw_path == "/" {
        "/index.html"
    } else {
        raw_path
    };

    if is_cross_site_request(&request) || is_subframe_request(&request) {
        return Response::builder()
            .status(StatusCode::FORBIDDEN)
            .header(header::CONTENT_TYPE, "text/plain")
            .header("X-Content-Type-Options", "nosniff")
            .header("X-Frame-Options", "DENY")
            .header("Content-Security-Policy", "frame-ancestors 'none'")
            .body(b"Forbidden".to_vec())
            .unwrap();
    }

    if (path.starts_with("/ethernet/") || path.starts_with("/hermes/")) && !is_allowed_origin(&request) {
        return Response::builder()
            .status(StatusCode::FORBIDDEN)
            .header(header::CONTENT_TYPE, "text/plain")
            .header("X-Content-Type-Options", "nosniff")
            .header("X-Frame-Options", "DENY")
            .header("Content-Security-Policy", "frame-ancestors 'none'")
            .body(b"Forbidden".to_vec())
            .unwrap();
    }

    // 1. /index.html
    if path == "/index.html" {
        let dist = settings::get_dist_dir();
        let index_path = dist.join("index.html");
        match fs::read_to_string(&index_path) {
            Ok(mut html) => {
                eprintln!("[ethernet] serving /index.html from {}", index_path.display());
                let loader_path = settings::get_electron_asset("loader.js");
                let loader_ver = fs::metadata(&loader_path)
                    .ok()
                    .map(|m| {
                        let secs = m.modified()
                            .ok()
                            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                            .map(|d| d.as_secs())
                            .unwrap_or(0);
                        format!("{}-{}", m.len(), secs)
                    })
                    .unwrap_or_else(|| "1".to_string());
                let (bridge_src, loader_src) = if http_server_port().is_some() {
                    ("./ethernet/bridge.js", format!("./ethernet/loader.js?v={}", loader_ver))
                } else {
                    ("/ethernet/bridge.js", format!("/ethernet/loader.js?v={}", loader_ver))
                };
                let inject = format!(
                    "<script src=\"{}\"></script>\n<script src=\"{}\"></script>\n",
                    bridge_src, loader_src
                );
                if http_server_port().is_some() {
                    html = html
                        .replace(" crossorigin ", " ")
                        .replace(" crossorigin>", ">");
                }
                if !html.contains("/ethernet/bridge.js") {
                    if let Some(pos) = html.find("</head>") {
                        html.insert_str(pos, &inject);
                    } else {
                        html.push_str(&inject);
                    }
                }
                return Response::builder()
                    .status(StatusCode::OK)
                    .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
                    .header("X-Content-Type-Options", "nosniff")
                    .header("X-Frame-Options", "DENY")
                    .header("Content-Security-Policy", "frame-ancestors 'none'; object-src 'none'; base-uri 'none'; form-action 'none'")
                    .header(header::CACHE_CONTROL, "no-store, no-cache, must-revalidate")
                    .body(html.into_bytes())
                    .unwrap();
            }
            Err(e) => {
                eprintln!("[ethernet] ERROR reading {}: {}", index_path.display(), e);
            }
        }
    }

    // 1.1 /ethernet/bridge.js
    if path == "/ethernet/bridge.js" {
        let content = include_str!("bridge.js");
        return Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, "application/javascript; charset=utf-8")
            .header("X-Content-Type-Options", "nosniff")
            .body(content.as_bytes().to_vec())
            .unwrap();
    }

    // 1.2 /ethernet/debug-log (diagnostics from WebKitGTK console/errors -> stderr)
    if path == "/ethernet/debug-log" || path == "/hermes/debug-log" {
        let body = request.body();
        let max_len = body.len().min(1024);
        let msg = String::from_utf8_lossy(&body[..max_len]).replace(['\r', '\n'], " ");
        eprintln!("[ethernet][js] {}", msg.trim());
        return Response::builder()
            .status(StatusCode::NO_CONTENT)
            .body(Vec::new())
            .unwrap();
    }

    // 2. /ethernet/loader.js
    if path == "/ethernet/loader.js" || path == "/hermes/loader.js" {
        let loader_path = settings::get_electron_asset("loader.js");
        let content = fs::read_to_string(&loader_path).unwrap_or_else(|_| {
            "console.log('[ethernet] fallback loader');".to_string()
        });
        return Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, "application/javascript; charset=utf-8")
            .header("X-Content-Type-Options", "nosniff")
            .header(header::CACHE_CONTROL, "no-store, no-cache, must-revalidate")
            .body(content.into_bytes())
            .unwrap();
    }

    // 2.1 /ethernet/notifications.html + notifications.js (custom non-native notification overlay)
    if path == "/ethernet/notifications.html" || path == "/hermes/notifications.html" {
        let notif_path = settings::get_electron_asset("notifications.html");
        let content = fs::read_to_string(&notif_path)
            .unwrap_or_else(|_| "<!doctype html><html><body></body></html>".to_string());
        return Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
            .header("X-Content-Type-Options", "nosniff")
            .header("X-Frame-Options", "DENY")
            .header("Content-Security-Policy", "frame-ancestors 'none'; object-src 'none'; base-uri 'none'")
            .header(header::CACHE_CONTROL, "no-store, no-cache, must-revalidate")
            .body(content.into_bytes())
            .unwrap();
    }

    if path == "/ethernet/notifications.js" || path == "/hermes/notifications.js" {
        let notif_js_path = settings::get_electron_asset("notifications.js");
        let content = fs::read_to_string(&notif_js_path).unwrap_or_default();
        return Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, "application/javascript; charset=utf-8")
            .header("X-Content-Type-Options", "nosniff")
            .header(header::CACHE_CONTROL, "no-store, no-cache, must-revalidate")
            .body(content.into_bytes())
            .unwrap();
    }

    // 2.2 /ethernet/tray-menu.html + tray-menu.js (styled tray popup menu)
    if path == "/ethernet/tray-menu.html" || path == "/hermes/tray-menu.html" {
        let menu_path = settings::get_electron_asset("tray-menu.html");
        let content = fs::read_to_string(&menu_path)
            .unwrap_or_else(|_| "<!doctype html><html><body></body></html>".to_string());
        return Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
            .header("X-Content-Type-Options", "nosniff")
            .header("X-Frame-Options", "DENY")
            .header("Content-Security-Policy", "frame-ancestors 'none'; object-src 'none'; base-uri 'none'")
            .header(header::CACHE_CONTROL, "no-store, no-cache, must-revalidate")
            .body(content.into_bytes())
            .unwrap();
    }

    if path == "/ethernet/tray-menu.js" || path == "/hermes/tray-menu.js" {
        let menu_js_path = settings::get_electron_asset("tray-menu.js");
        let content = fs::read_to_string(&menu_js_path).unwrap_or_default();
        return Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, "application/javascript; charset=utf-8")
            .header("X-Content-Type-Options", "nosniff")
            .header(header::CACHE_CONTROL, "no-store, no-cache, must-revalidate")
            .body(content.into_bytes())
            .unwrap();
    }

    // 3. /ethernet/themes.css
    if path == "/ethernet/themes.css" || path == "/hermes/themes.css" {
        let themes_dir = settings::get_themes_dir();
        let mut css = String::new();
        if let Ok(entries) = fs::read_dir(&themes_dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.extension().map_or(false, |ext| ext == "css") {
                    if let Ok(text) = fs::read_to_string(&p) {
                        let safe = security::sanitize_theme_css(&text);
                        css.push_str(&format!("/* theme: {:?} */\n{}\n", p.file_name(), safe));
                    }
                }
            }
        }
        return Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, "text/css; charset=utf-8")
            .header("X-Content-Type-Options", "nosniff")
            .body(css.into_bytes())
            .unwrap();
    }

    // 4. /ethernet/config.json
    if path == "/ethernet/config.json" || path == "/hermes/config.json" {
        let s = settings::read_settings();
        let theme = s.get("theme").and_then(|t| t.as_str()).unwrap_or("default");
        let res = serde_json::json!({ "theme": theme });
        return Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, "application/json; charset=utf-8")
            .header("X-Content-Type-Options", "nosniff")
            .body(res.to_string().into_bytes())
            .unwrap();
    }

    // 4.1 /ethernet/tg-bridge.json
    if path == "/ethernet/tg-bridge.json" || path == "/hermes/tg-bridge.json" {
        let descriptor = crate::tg_proxy_bridge::get_bridge_descriptor();
        return Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, "application/json; charset=utf-8")
            .header("X-Content-Type-Options", "nosniff")
            .header(header::CACHE_CONTROL, "no-store, no-cache, must-revalidate")
            .body(descriptor.to_string().into_bytes())
            .unwrap();
    }

    // 5. /ethernet/mod.json
    if path == "/ethernet/mod.json" || path == "/hermes/mod.json" {
        let s = settings::read_settings();
        let mod_val = s.get("mod").cloned().unwrap_or(serde_json::json!({}));
        return Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, "application/json; charset=utf-8")
            .header("X-Content-Type-Options", "nosniff")
            .body(mod_val.to_string().into_bytes())
            .unwrap();
    }

    // 6. /ethernet/wallpaper.json
    if path == "/ethernet/wallpaper.json" || path == "/hermes/wallpaper.json" {
        let mut wp = serde_json::json!({
            "slug": null,
            "file": null
        });
        let mut explicitly_cleared = false;

        let query_theme = uri.query().and_then(|q| {
            q.split('&').find_map(|pair| {
                let mut parts = pair.split('=');
                if parts.next() == Some("theme") {
                    parts.next().map(|v| v.to_string())
                } else {
                    None
                }
            })
        });

        let s = settings::read_settings();
        let active_theme = query_theme.or_else(|| s.get("theme").and_then(|t| t.as_str()).map(|t| t.to_string()));

        if let Some(t_name) = active_theme {
            let decoded_t = url_decode_path(&t_name);
            let safe_name = security::sanitize_single_name(
                &decoded_t,
                &[".css", ".json", ".eth-theme", ".eth"],
            )
            .unwrap_or_default();

            if !safe_name.is_empty() {
                // Check if themeWallpapers has a specific entry (or explicit clear tombstone) for this theme
                if let Some(tw) = s.get("themeWallpapers").and_then(|tw| tw.as_object()) {
                    if let Some(w) = tw.get(&safe_name) {
                        let is_cleared = w.is_null()
                            || w.get("cleared").and_then(|c| c.as_bool()).unwrap_or(false)
                            || w.get("file").map_or(true, |f| f.is_null() || f.as_str().map_or(false, |s| s.trim().is_empty()));
                        if is_cleared {
                            explicitly_cleared = true;
                            wp = serde_json::json!({ "file": null, "cleared": true });
                        } else {
                            wp = w.clone();
                        }
                    }
                }

                if !explicitly_cleared && wp.get("file").map_or(true, |f| f.is_null()) {
                    let themes_dir = settings::get_themes_dir();
                    let candidate_names = [
                        format!("{}.json", safe_name),
                        format!("{}.eth", safe_name),
                        format!("{}.css", safe_name),
                        format!("{}.eth-theme", safe_name),
                    ];
                    for cname in &candidate_names {
                        let Some(cand) = security::resolve_contained_path(&themes_dir, cname) else {
                            continue;
                        };
                        if cand.exists() && cand.is_file() {
                            if let Ok(content) = fs::read_to_string(&cand) {
                                if cand.extension().map_or(false, |e| e == "json" || e == "eth") {
                                    if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&content) {
                                        if let Some(w) = parsed.get("wallpaper") {
                                            if let Some(safe_w) = sanitize_extracted_wallpaper(w) {
                                                wp = safe_w;
                                                break;
                                            }
                                        }
                                    }
                                } else {
                                    if let Some(start) = content.find("@wallpaper") {
                                        let rest = &content[start + 10..];
                                        let comment_end = rest.find("*/").unwrap_or(rest.len());
                                        let candidate = &rest[..comment_end];
                                        if let Some(brace_start) = candidate.find('{') {
                                            if let Some(brace_end) = candidate.rfind('}') {
                                                let json_slice = &candidate[brace_start..=brace_end];
                                                if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(json_slice) {
                                                    if let Some(safe_w) = sanitize_extracted_wallpaper(&parsed) {
                                                        wp = safe_w;
                                                        break;
                                                    }
                                                }
                                            }
                                        }
                                    }
                                    if wp.get("file").map_or(true, |f| f.is_null()) {
                                        if let Some(bg_start) = content.find("--custom-background") {
                                            let rest = &content[bg_start..];
                                            if let Some(url_start) = rest.find("url(") {
                                                let rest_url = &rest[url_start + 4..];
                                                if let Some(url_end) = rest_url.find(')') {
                                                    let raw_url = rest_url[..url_end].trim().trim_matches('\'').trim_matches('"');
                                                    let cand_wp = serde_json::json!({
                                                        "file": raw_url,
                                                        "kind": "image",
                                                        "slug": "custom-bg"
                                                    });
                                                    if let Some(safe_w) = sanitize_extracted_wallpaper(&cand_wp) {
                                                        wp = safe_w;
                                                        break;
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        if !explicitly_cleared && wp.get("file").map_or(true, |f| f.is_null()) {
            if let Some(w) = s.get("wallpaper") {
                if !w.is_null() {
                    wp = w.clone();
                }
            }
        }

        return Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, "application/json; charset=utf-8")
            .header("X-Content-Type-Options", "nosniff")
            .body(wp.to_string().into_bytes())
            .unwrap();
    }

    // 7. /ethernet/theme/<name>.css
    if (path.starts_with("/ethernet/theme/") || path.starts_with("/hermes/theme/")) && path.ends_with(".css") {
        let prefix = if path.starts_with("/ethernet/theme/") {
            "/ethernet/theme/"
        } else {
            "/hermes/theme/"
        };
        let raw_name = url_decode_path(&path[prefix.len()..path.len() - 4]);
        if let Ok(clean_name) = security::sanitize_single_name(&raw_name, &[".css", ".json", ".eth-theme", ".eth"]) {
            let themes_dir = settings::get_themes_dir();
            let candidate_names = [
                format!("{}.css", clean_name),
                format!("{}.json", clean_name),
                format!("{}.eth", clean_name),
                format!("{}.eth-theme", clean_name),
            ];
            for cname in &candidate_names {
                let Some(target) = security::resolve_contained_path(&themes_dir, cname) else {
                    continue;
                };
                if target.exists() && target.is_file() {
                    if let Ok(content) = fs::read_to_string(&target) {
                        if target.extension().map_or(false, |e| e == "css") {
                            let safe_css = security::sanitize_theme_css(&content);
                            return Response::builder()
                                .status(StatusCode::OK)
                                .header(header::CONTENT_TYPE, "text/css; charset=utf-8")
                                .header("X-Content-Type-Options", "nosniff")
                                .body(safe_css.into_bytes())
                                .unwrap();
                        }
                        if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&content) {
                            let raw_css = parsed.get("css").and_then(|c| c.as_str()).unwrap_or("");
                            let mut css = if !raw_css.is_empty() {
                                security::sanitize_theme_css(raw_css)
                            } else {
                                String::new()
                            };
                            if css.is_empty() {
                                if let Some(colors) = parsed.get("mod").and_then(|m| m.get("colors")).and_then(|c| c.as_object()) {
                                    css.push_str(":root {\n");
                                    for (k, v) in colors {
                                        if let Some(val) = v.as_str() {
                                            if security::is_safe_css_var_name(k) && security::is_safe_css_var_value(val) {
                                                css.push_str(&format!("  {}: {};\n", k.trim(), val.trim()));
                                            }
                                        }
                                    }
                                    css.push_str("}\n");
                                }
                            }
                            return Response::builder()
                                .status(StatusCode::OK)
                                .header(header::CONTENT_TYPE, "text/css; charset=utf-8")
                                .header("X-Content-Type-Options", "nosniff")
                                .body(css.into_bytes())
                                .unwrap();
                        }
                    }
                }
            }
        }
    }

    // 8. /ethernet/plugins/manifests.json
    if path == "/ethernet/plugins/manifests.json" || path == "/hermes/plugins/manifests.json" {
        let list = crate::plugins::list_plugins(true);
        return Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, "application/json; charset=utf-8")
            .header("X-Content-Type-Options", "nosniff")
            .header(header::CACHE_CONTROL, "no-store, no-cache, must-revalidate")
            .body(serde_json::to_string(&list).unwrap_or_default().into_bytes())
            .unwrap();
    }

    // 9. /ethernet/plugins/<id>/index.js (strictly allow only <valid_plugin_id>/index.js)
    if path.starts_with("/ethernet/plugins/") || path.starts_with("/hermes/plugins/") {
        let prefix = if path.starts_with("/ethernet/plugins/") {
            "/ethernet/plugins/"
        } else {
            "/hermes/plugins/"
        };
        let rel = url_decode_path(&path[prefix.len()..]);
        let parts: Vec<&str> = rel.split('/').collect();
        if parts.len() != 2 || !crate::plugins::is_valid_plugin_id(parts[0]) || parts[1] != "index.js" {
            return Response::builder()
                .status(StatusCode::FORBIDDEN)
                .header(header::CONTENT_TYPE, "text/plain")
                .header("X-Content-Type-Options", "nosniff")
                .body(b"Forbidden".to_vec())
                .unwrap();
        }
        let safe_rel = format!("{}/index.js", parts[0]);
        if let Some(target) = security::resolve_contained_path(&settings::get_plugins_dir(), &safe_rel) {
            if target.exists() && target.is_file() {
                if let Ok(data) = fs::read(&target) {
                    return Response::builder()
                        .status(StatusCode::OK)
                        .header(header::CONTENT_TYPE, "application/javascript; charset=utf-8")
                        .header("X-Content-Type-Options", "nosniff")
                        .header("Content-Security-Policy", "default-src 'none'")
                        .body(data)
                        .unwrap();
                }
            }
        }
    }

    // 10. /ethernet/wallpapers/<file>
    if path.starts_with("/ethernet/wallpapers/") || path.starts_with("/hermes/wallpapers/") {
        let prefix = if path.starts_with("/ethernet/wallpapers/") {
            "/ethernet/wallpapers/"
        } else {
            "/hermes/wallpapers/"
        };
        let filename = url_decode_path(&path[prefix.len()..]);
        if !crate::commands::is_allowed_wallpaper_ext(&filename) {
            return Response::builder()
                .status(StatusCode::FORBIDDEN)
                .header(header::CONTENT_TYPE, "text/plain")
                .header("X-Content-Type-Options", "nosniff")
                .body(b"Forbidden".to_vec())
                .unwrap();
        }
        if let Some(target) = security::resolve_contained_path(&settings::get_wallpapers_dir(), &filename) {
            if target.exists() && target.is_file() {
                if let Ok(mut file) = File::open(&target) {
                    if let Ok(meta) = file.metadata() {
                        let total_len = meta.len();
                        let mime = mime_guess::from_path(&target).first_or_octet_stream();
                        let svg_csp = "sandbox; default-src 'none'";

                        // Range streaming for videos (mp4, webm) in Chromium / WebView2
                        if total_len > 0 {
                            if let Some(range_header) = request.headers().get("range").and_then(|h| h.to_str().ok()) {
                                if let Some((start, end)) = parse_byte_range(
                                    range_header,
                                    total_len,
                                    WALLPAPER_OPEN_RANGE_CHUNK_BYTES,
                                ) {
                                    let len = (end - start + 1) as usize;
                                    let mut chunk = Vec::with_capacity(len);
                                    if file.seek(SeekFrom::Start(start)).is_ok()
                                        && file.take(len as u64).read_to_end(&mut chunk).is_ok()
                                    {
                                        return Response::builder()
                                            .status(StatusCode::PARTIAL_CONTENT)
                                            .header(header::CONTENT_TYPE, mime.as_ref())
                                            .header(header::ACCEPT_RANGES, "bytes")
                                            .header(header::CONTENT_RANGE, format!("bytes {}-{}/{}", start, end, total_len))
                                            .header(header::CONTENT_LENGTH, chunk.len().to_string())
                                            .header("X-Content-Type-Options", "nosniff")
                                            .header("Content-Security-Policy", svg_csp)
                                            .body(chunk)
                                            .unwrap();
                                    }
                                }
                            }
                        }

                        if let Ok(data) = fs::read(&target) {
                            return Response::builder()
                                .status(StatusCode::OK)
                                .header(header::CONTENT_TYPE, mime.as_ref())
                                .header(header::ACCEPT_RANGES, "bytes")
                                .header(header::CONTENT_LENGTH, data.len().to_string())
                                .header("X-Content-Type-Options", "nosniff")
                                .header("Content-Security-Policy", svg_csp)
                                .body(data)
                                .unwrap();
                        }
                    }
                }
            }
        }
    }

    // 10.5 /ethernet/translations/<pair>/<filename>
    if path.starts_with("/ethernet/translations/") || path.starts_with("/hermes/translations/") {
        let prefix = if path.starts_with("/ethernet/translations/") {
            "/ethernet/translations/"
        } else {
            "/hermes/translations/"
        };
        let rel = url_decode_path(&path[prefix.len()..]);
        let parts: Vec<&str> = rel.split('/').collect();
        if parts.len() != 2
            || !crate::translations::is_valid_lang_pair(parts[0])
            || !crate::translations::is_valid_model_filename(parts[1])
        {
            return Response::builder()
                .status(StatusCode::FORBIDDEN)
                .header(header::CONTENT_TYPE, "text/plain")
                .header("X-Content-Type-Options", "nosniff")
                .body(b"Forbidden".to_vec())
                .unwrap();
        }
        if let Some(target) = crate::translations::resolve_model_file(parts[0], parts[1]) {
            if let Ok(data) = fs::read(&target) {
                let (content_type, cache_control) = if parts[1].ends_with(".json") {
                    ("application/json; charset=utf-8", "no-store")
                } else {
                    ("application/octet-stream", "public, max-age=31536000, immutable")
                };
                return Response::builder()
                    .status(StatusCode::OK)
                    .header(header::CONTENT_TYPE, content_type)
                    .header("X-Content-Type-Options", "nosniff")
                    .header(header::CACHE_CONTROL, cache_control)
                    .body(data)
                    .unwrap();
            }
        }
    }

    // 10.6 /ethernet/transcriptions/<model>/<relpath>
    if path.starts_with("/ethernet/transcriptions/") || path.starts_with("/hermes/transcriptions/") {
        let prefix = if path.starts_with("/ethernet/transcriptions/") {
            "/ethernet/transcriptions/"
        } else {
            "/hermes/transcriptions/"
        };
        let rel = url_decode_path(&path[prefix.len()..]);
        if let Some((model_id, file_rel)) = rel.split_once('/') {
            if !crate::transcriptions::is_valid_model_id(model_id)
                || !crate::transcriptions::is_valid_model_relpath(file_rel)
            {
                return Response::builder()
                    .status(StatusCode::FORBIDDEN)
                    .header(header::CONTENT_TYPE, "text/plain")
                    .header("X-Content-Type-Options", "nosniff")
                    .body(b"Forbidden".to_vec())
                    .unwrap();
            }
            if let Some(target) = crate::transcriptions::resolve_model_file(model_id, file_rel) {
                if let Ok(data) = fs::read(&target) {
                    let (content_type, cache_control) = if file_rel.ends_with(".json") {
                        ("application/json; charset=utf-8", "no-store")
                    } else if file_rel.ends_with(".txt") {
                        ("text/plain; charset=utf-8", "public, max-age=31536000, immutable")
                    } else {
                        ("application/octet-stream", "public, max-age=31536000, immutable")
                    };
                    return Response::builder()
                        .status(StatusCode::OK)
                        .header(header::CONTENT_TYPE, content_type)
                        .header("X-Content-Type-Options", "nosniff")
                        .header(header::CACHE_CONTROL, cache_control)
                        .body(data)
                        .unwrap();
                }
            }
        } else {
            return Response::builder()
                .status(StatusCode::FORBIDDEN)
                .header(header::CONTENT_TYPE, "text/plain")
                .header("X-Content-Type-Options", "nosniff")
                .body(b"Forbidden".to_vec())
                .unwrap();
        }
    }

    // 11. Static files from client/dist
    let clean_path = url_decode_path(path.trim_start_matches('/'));
    if let Some(target) = security::resolve_contained_path(&settings::get_dist_dir(), &clean_path) {
        if target.exists() && target.is_file() {
            if let Ok(data) = fs::read(&target) {
                let mime_str = if clean_path.ends_with(".js") || clean_path.ends_with(".mjs") {
                    "application/javascript; charset=utf-8".to_string()
                } else if clean_path.ends_with(".css") {
                    "text/css; charset=utf-8".to_string()
                } else if clean_path.ends_with(".wasm") {
                    "application/wasm".to_string()
                } else {
                    mime_guess::from_path(&target).first_or_octet_stream().to_string()
                };
                return Response::builder()
                    .status(StatusCode::OK)
                    .header(header::CONTENT_TYPE, mime_str)
                    .header("X-Content-Type-Options", "nosniff")
                    .header(header::CACHE_CONTROL, "public, max-age=31536000, immutable")
                    .body(data)
                    .unwrap();
            }
        }
    }

    // 404 Fallback
    eprintln!("[ethernet] 404 Not Found: {}", path);
    Response::builder()
        .status(StatusCode::NOT_FOUND)
        .header(header::CONTENT_TYPE, "text/plain")
        .header("X-Content-Type-Options", "nosniff")
        .body(b"Not Found".to_vec())
        .unwrap()
}

#[cfg(test)]
mod tests {
    use super::{handle_app_request, is_allowed_origin, parse_byte_range, WALLPAPER_OPEN_RANGE_CHUNK_BYTES};
    use tauri::http::{Request, StatusCode};

    #[test]
    fn parses_and_clamps_wallpaper_byte_ranges() {
        let total = 10 * 1024 * 1024;
        assert_eq!(
            parse_byte_range("bytes=0-", total, WALLPAPER_OPEN_RANGE_CHUNK_BYTES),
            Some((0, WALLPAPER_OPEN_RANGE_CHUNK_BYTES - 1))
        );
        assert_eq!(
            parse_byte_range("bytes=1024-4095", total, WALLPAPER_OPEN_RANGE_CHUNK_BYTES),
            Some((1024, 4095))
        );
        assert_eq!(
            parse_byte_range("bytes=100-99999999", 500, WALLPAPER_OPEN_RANGE_CHUNK_BYTES),
            Some((100, 499))
        );
        assert_eq!(
            parse_byte_range("bytes=500-600", 500, WALLPAPER_OPEN_RANGE_CHUNK_BYTES),
            None
        );
        assert_eq!(
            parse_byte_range("bytes=300-200", 500, WALLPAPER_OPEN_RANGE_CHUNK_BYTES),
            None
        );
        assert_eq!(
            parse_byte_range("bytes=-500", 500, WALLPAPER_OPEN_RANGE_CHUNK_BYTES),
            None
        );
    }

    #[test]
    fn blocks_subframe_dest_requests() {
        let req_index = Request::builder()
            .uri("http://app.localhost/index.html")
            .header("sec-fetch-dest", "iframe")
            .body(Vec::new())
            .unwrap();
        let resp_index = handle_app_request(req_index);
        assert_eq!(resp_index.status(), StatusCode::FORBIDDEN);
        assert_eq!(
            resp_index.headers().get("x-frame-options").and_then(|v| v.to_str().ok()),
            Some("DENY")
        );

        let req_manifests = Request::builder()
            .uri("http://app.localhost/ethernet/plugins/manifests.json")
            .header("sec-fetch-dest", "iframe")
            .body(Vec::new())
            .unwrap();
        assert_eq!(handle_app_request(req_manifests).status(), StatusCode::FORBIDDEN);

        let req_asset_iframe = Request::builder()
            .uri("http://app.localhost/assets/foo.js")
            .header("sec-fetch-dest", "iframe")
            .body(Vec::new())
            .unwrap();
        assert_eq!(handle_app_request(req_asset_iframe).status(), StatusCode::FORBIDDEN);
    }

    #[test]
    fn blocks_cross_site_and_enforces_isolation_headers() {
        let req_cross_site = Request::builder()
            .uri("http://app.localhost/assets/foo.js")
            .header("sec-fetch-site", "cross-site")
            .body(Vec::new())
            .unwrap();
        assert_eq!(handle_app_request(req_cross_site).status(), StatusCode::FORBIDDEN);

        let req_cross_index = Request::builder()
            .uri("http://app.localhost/index.html")
            .header("sec-fetch-site", "cross-site")
            .body(Vec::new())
            .unwrap();
        assert_eq!(handle_app_request(req_cross_index).status(), StatusCode::FORBIDDEN);

        let req_bridge = Request::builder()
            .uri("http://app.localhost/ethernet/bridge.js")
            .header("origin", "app://localhost")
            .body(Vec::new())
            .unwrap();
        let resp = handle_app_request(req_bridge);
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(
            resp.headers().get("cross-origin-resource-policy").and_then(|v| v.to_str().ok()),
            Some("same-origin")
        );
        assert_eq!(
            resp.headers().get("x-frame-options").and_then(|v| v.to_str().ok()),
            Some("DENY")
        );
        assert_eq!(
            resp.headers().get("x-content-type-options").and_then(|v| v.to_str().ok()),
            Some("nosniff")
        );
        assert_eq!(
            resp.headers().get("referrer-policy").and_then(|v| v.to_str().ok()),
            Some("no-referrer")
        );
    }

    #[test]
    fn blocks_null_and_external_origins_on_ethernet_routes() {
        let req_null = Request::builder()
            .uri("http://app.localhost/ethernet/plugins/manifests.json")
            .header("origin", "null")
            .body(Vec::new())
            .unwrap();
        assert!(!is_allowed_origin(&req_null));
        assert_eq!(handle_app_request(req_null).status(), StatusCode::FORBIDDEN);

        let req_ext = Request::builder()
            .uri("http://app.localhost/ethernet/themes.css")
            .header("origin", "https://evil.example")
            .body(Vec::new())
            .unwrap();
        assert!(!is_allowed_origin(&req_ext));
        assert_eq!(handle_app_request(req_ext).status(), StatusCode::FORBIDDEN);
    }

    #[test]
    fn allows_app_origin_on_ethernet_routes() {
        for origin in ["http://app.localhost", "https://app.localhost", "app://localhost"] {
            let req = Request::builder()
                .uri("http://app.localhost/ethernet/bridge.js")
                .header("origin", origin)
                .body(Vec::new())
                .unwrap();
            assert!(is_allowed_origin(&req), "expected origin {origin} to be allowed");
        }
    }

    #[test]
    fn plugins_route_rejects_html_svg_and_subpaths() {
        for bad_uri in [
            "http://app.localhost/ethernet/plugins/demo/evil.html",
            "http://app.localhost/ethernet/plugins/demo/icon.svg",
            "http://app.localhost/ethernet/plugins/demo/manifest.json",
            "http://app.localhost/ethernet/plugins/demo/sub/index.js",
            "http://app.localhost/ethernet/plugins/../bad/index.js",
        ] {
            let req = Request::builder()
                .uri(bad_uri)
                .header("origin", "app://localhost")
                .body(Vec::new())
                .unwrap();
            assert_eq!(handle_app_request(req).status(), StatusCode::FORBIDDEN, "expected 403 for {bad_uri}");
        }
    }

    #[test]
    fn translations_route_rejects_traversal_and_executable_extensions() {
        for bad_uri in [
            "http://app.localhost/ethernet/translations/en-ru/evil.html",
            "http://app.localhost/ethernet/translations/en-ru/payload.js",
            "http://app.localhost/ethernet/translations/../bad/model.bin",
            "http://app.localhost/ethernet/translations/en-ru/sub/model.bin",
        ] {
            let req = Request::builder()
                .uri(bad_uri)
                .header("origin", "app://localhost")
                .body(Vec::new())
                .unwrap();
            assert_eq!(handle_app_request(req).status(), StatusCode::FORBIDDEN, "expected 403 for {bad_uri}");
        }
    }

    #[test]
    fn strip_token_prefix_validates_and_preserves_query() {
        let tok = "a".repeat(64);
        let path_idx = format!("/__eth/{}/index.html?foo=1", tok);
        assert_eq!(super::strip_token_prefix(&path_idx, &tok), Some("/index.html?foo=1"));
        let path_asset = format!("/__eth/{}/assets/main.js", tok);
        assert_eq!(super::strip_token_prefix(&path_asset, &tok), Some("/assets/main.js"));
        let wrong_tok = format!("/__eth/{}/index.html", "b".repeat(64));
        assert_eq!(super::strip_token_prefix(&wrong_tok, &tok), None);
        assert_eq!(super::strip_token_prefix(&format!("/__eth/{}", tok), &tok), None);
    }

    #[test]
    fn debug_log_endpoint_returns_no_content() {
        let req = Request::builder()
            .method("POST")
            .uri("http://app.localhost/ethernet/debug-log")
            .header("origin", "app://localhost")
            .body(b"diag: ok".to_vec())
            .unwrap();
        let resp = handle_app_request(req);
        assert_eq!(resp.status(), StatusCode::NO_CONTENT);
    }
}
