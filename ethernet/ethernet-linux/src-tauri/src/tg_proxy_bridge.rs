use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock, RwLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use aes::cipher::{KeyIvInit, StreamCipher};
use aes::Aes256;
use base64::Engine;
use ctr::Ctr128BE;
use futures_util::{SinkExt, StreamExt};
use hmac::{Hmac, Mac};
use native_tls::{Protocol, TlsConnector};
use rand::{rngs::OsRng, Rng, RngCore};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, Semaphore};
use tokio_native_tls::TlsConnector as TokioTlsConnector;
use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tokio_tungstenite::tungstenite::http::{HeaderValue, StatusCode};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::Connector;
use x25519_dalek::{EphemeralSecret, PublicKey};

use crate::{security, settings};

type HmacSha256 = Hmac<Sha256>;
type Aes256Ctr = Ctr128BE<Aes256>;

pub const DEFAULT_TG_WS_EDGE_IP: &str = "149.154.167.220";

const MAX_CONCURRENT_STREAMS: usize = 64;
const MAX_MTPROTO_FRAME_BYTES: usize = 16 * 1024 * 1024;
const MAX_WEBPROXY_FRAME_BYTES: usize = 1024 * 1024;
const MAX_TLS_RECORD_PAYLOAD: usize = 16384;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const DNS_TIMEOUT: Duration = Duration::from_secs(6);

// tproxy-server binary multiplexing frame opcodes
const FRAME_OPEN: u8 = 0x01;
const FRAME_DATA: u8 = 0x02;
const FRAME_CLOSE: u8 = 0x03;
const FRAME_WINDOW: u8 = 0x04;
const FRAME_PING: u8 = 0x05;
const FRAME_PONG: u8 = 0x06;
const FRAME_HELLO: u8 = 0x10;
const FRAME_WELCOME: u8 = 0x11;
const FRAME_BYE: u8 = 0x1F;
const INITIAL_WINDOW_BYTES: u32 = 4 * 1024 * 1024;

static BRIDGE_PORT: OnceLock<u16> = OnceLock::new();
static BRIDGE_TOKEN: OnceLock<String> = OnceLock::new();
static ACTIVE_TG_PROXY: OnceLock<Arc<RwLock<Option<ActiveTgProxy>>>> = OnceLock::new();
static BRIDGE_REVISION: AtomicU64 = AtomicU64::new(1);
static STREAM_SEMAPHORE: OnceLock<Arc<Semaphore>> = OnceLock::new();

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MtprotoSecretMode {
    Plain { secret: [u8; 16] },
    Padded { secret: [u8; 16] },
    FakeTls { secret: [u8; 16], domain: String },
}

impl MtprotoSecretMode {
    pub fn secret_bytes(&self) -> &[u8; 16] {
        match self {
            Self::Plain { secret } | Self::Padded { secret } | Self::FakeTls { secret, .. } => secret,
        }
    }

    #[cfg(test)]
    pub fn kind_name(&self) -> &'static str {
        match self {
            Self::Plain { .. } => "plain",
            Self::Padded { .. } => "dd",
            Self::FakeTls { .. } => "ee",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActiveTgProxy {
    pub protocol: String,
    pub server: String,
    pub port: u16,
    pub secret: Option<String>,
    pub path: Option<String>,
}

fn active_store() -> &'static Arc<RwLock<Option<ActiveTgProxy>>> {
    ACTIVE_TG_PROXY.get_or_init(|| Arc::new(RwLock::new(None)))
}

fn stream_semaphore() -> &'static Arc<Semaphore> {
    STREAM_SEMAPHORE.get_or_init(|| Arc::new(Semaphore::new(MAX_CONCURRENT_STREAMS)))
}

fn bridge_token() -> &'static str {
    BRIDGE_TOKEN
        .get_or_init(|| {
            let mut bytes = [0u8; 32];
            OsRng.fill_bytes(&mut bytes);
            hex::encode(bytes)
        })
        .as_str()
}

pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff: u8 = 0;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn is_valid_tls_sni_domain(domain: &str) -> bool {
    let d = domain.trim();
    if d.is_empty() || d.len() > 253 {
        return false;
    }
    if d.starts_with('.') || d.ends_with('.') || d.starts_with('-') || d.ends_with('-') || d.contains("..") {
        return false;
    }
    d.chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
}

/// Decodes and validates an MTProto secret in either hex or base64url form.
pub fn parse_mtproto_secret_bytes(raw: &str) -> Result<(Vec<u8>, MtprotoSecretMode), String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 512 {
        return Err("MTProto secret must be 32..512 characters".to_string());
    }
    if trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("MTProto secret cannot contain whitespace or control characters".to_string());
    }

    let decoded = if trimmed.len() % 2 == 0 && trimmed.chars().all(|c| c.is_ascii_hexdigit()) {
        hex::decode(trimmed).map_err(|_| "Invalid hex MTProto secret".to_string())?
    } else {
        let standard_padded = trimmed.replace('-', "+").replace('_', "/");
        base64::engine::general_purpose::STANDARD_NO_PAD
            .decode(standard_padded.trim_end_matches('='))
            .map_err(|_| "Invalid MTProto secret (expected hex or base64url)".to_string())?
    };

    if decoded.len() == 16 {
        let mut key = [0u8; 16];
        key.copy_from_slice(&decoded);
        return Ok((decoded, MtprotoSecretMode::Plain { secret: key }));
    }

    if decoded.len() == 17 && decoded[0] == 0xdd {
        let mut key = [0u8; 16];
        key.copy_from_slice(&decoded[1..17]);
        return Ok((decoded, MtprotoSecretMode::Padded { secret: key }));
    }

    if decoded.len() >= 18 && decoded[0] == 0xee {
        let mut key = [0u8; 16];
        key.copy_from_slice(&decoded[1..17]);
        let domain_str = std::str::from_utf8(&decoded[17..])
            .map_err(|_| "Fake-TLS domain in secret must be valid ASCII/UTF-8".to_string())?
            .to_ascii_lowercase();
        if !is_valid_tls_sni_domain(&domain_str) {
            return Err("Fake-TLS secret contains an invalid SNI hostname".to_string());
        }
        return Ok((
            decoded,
            MtprotoSecretMode::FakeTls {
                secret: key,
                domain: domain_str,
            },
        ));
    }

    Err("Unsupported MTProto secret format (expected 16B plain, dd+16B, or ee+16B+domain)".to_string())
}

pub fn validate_mtproto_secret(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim().to_string();
    let _ = parse_mtproto_secret_bytes(&trimmed)?;
    Ok(trimmed)
}

pub fn validate_webproxy_path(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    if trimmed.len() > 256
        || !trimmed.starts_with('/')
        || trimmed.contains("..")
        || trimmed.contains(['\r', '\n', '\0', '#'])
        || trimmed.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return Err("Invalid WEB proxy path".to_string());
    }
    Ok(trimmed.to_string())
}

/// Computes Telegram WEB Proxy capability token (`tdesktop-web-proxy-bridge-v1`).
pub fn derive_web_bridge_capability(secret_bytes: &[u8], canonical_host: &str) -> String {
    let host_clean = canonical_host
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_ascii_lowercase();
    let context = format!("tdesktop-web-proxy-bridge-v1\n{}", host_clean);
    let mut mac = <HmacSha256 as Mac>::new_from_slice(secret_bytes)
        .expect("HMAC accepts arbitrary key length");
    mac.update(context.as_bytes());
    let digest = mac.finalize().into_bytes();
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(digest)
}

pub fn validate_public_edge_ip(raw: &str) -> Result<String, String> {
    let clean = strip_ip_brackets(raw);
    let ip = clean
        .parse::<IpAddr>()
        .map_err(|_| "Invalid TG WS Edge IP address".to_string())?;
    if is_non_public_ip(ip) {
        return Err("TG WS Edge IP must be a public IP address".to_string());
    }
    Ok(ip.to_string())
}

fn read_active_tg_proxy_from_settings() -> Option<ActiveTgProxy> {
    let s = settings::read_settings();
    let ps = s.get("proxySettings").and_then(|v| v.as_object());

    if let Some(ps_obj) = ps {
        let enabled = ps_obj.get("enabled").and_then(|v| v.as_bool()).unwrap_or(false);
        let active_id = ps_obj.get("activeProxyId").and_then(|v| v.as_str()).unwrap_or("");
        if enabled && !active_id.is_empty() {
            if let Some(proxies) = ps_obj.get("proxies").and_then(|v| v.as_array()) {
                if let Some(proxy) = proxies
                    .iter()
                    .find(|p| p.get("id").and_then(|v| v.as_str()) == Some(active_id))
                {
                    let protocol = proxy
                        .get("protocol")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .trim()
                        .to_ascii_lowercase();
                    if matches!(protocol.as_str(), "socks5" | "socks4" | "http" | "https") {
                        return None;
                    }
                    if matches!(protocol.as_str(), "mtproto" | "webproxy") {
                        let server = proxy
                            .get("server")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .trim()
                            .to_string();
                        let port = proxy.get("port").and_then(|v| v.as_u64()).unwrap_or(0);
                        if security::is_valid_proxy_host(&server) && (1..=65535).contains(&port) {
                            let secret = proxy
                                .get("secret")
                                .and_then(|v| v.as_str())
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                                .map(str::to_string);

                            let sec_ok = if protocol == "mtproto" {
                                secret.as_deref().map_or(false, |sec| validate_mtproto_secret(sec).is_ok())
                            } else {
                                secret.as_deref().map_or(true, |sec| validate_mtproto_secret(sec).is_ok())
                            };

                            if sec_ok {
                                let path = proxy
                                    .get("path")
                                    .and_then(|v| v.as_str())
                                    .and_then(|p| validate_webproxy_path(p).ok())
                                    .filter(|p| !p.is_empty());

                                return Some(ActiveTgProxy {
                                    protocol,
                                    server,
                                    port: port as u16,
                                    secret,
                                    path,
                                });
                            }
                        }
                    }
                }
            }
        }
    }

    let bypass_obj = ps
        .and_then(|p| p.get("tgWsBypass"))
        .and_then(|v| v.as_object());
    let bypass_enabled = bypass_obj
        .and_then(|b| b.get("enabled"))
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    if !bypass_enabled {
        return None;
    }

    let edge_ip = bypass_obj
        .and_then(|b| b.get("edgeIp"))
        .and_then(|v| v.as_str())
        .and_then(|ip| validate_public_edge_ip(ip).ok())
        .unwrap_or_else(|| DEFAULT_TG_WS_EDGE_IP.to_string());

    Some(ActiveTgProxy {
        protocol: "tg_ws_bypass".to_string(),
        server: edge_ip,
        port: 443,
        secret: None,
        path: None,
    })
}

pub fn reload_from_settings() {
    let next = read_active_tg_proxy_from_settings();
    if let Ok(mut guard) = active_store().write() {
        *guard = next;
    }
    BRIDGE_REVISION.fetch_add(1, Ordering::Relaxed);
}

pub fn get_bridge_descriptor() -> serde_json::Value {
    let port = BRIDGE_PORT.get().copied();
    let active = active_store().read().ok().and_then(|g| g.clone());
    let revision = BRIDGE_REVISION.load(Ordering::Relaxed);

    match (port, active) {
        (Some(p), Some(cfg)) => serde_json::json!({
            "enabled": true,
            "protocol": cfg.protocol,
            "wsUrl": format!("ws://127.0.0.1:{}", p),
            "token": bridge_token(),
            "revision": revision
        }),
        _ => serde_json::json!({
            "enabled": false,
            "protocol": null,
            "wsUrl": null,
            "token": null,
            "revision": revision
        }),
    }
}

fn is_non_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_multicast()
                || v4.is_unspecified()
                || v4.is_broadcast()
                || v4.octets()[0] == 0
                || (v4.octets()[0] == 100 && (v4.octets()[1] & 0b1100_0000) == 64) // CGNAT 100.64/10
        }
        IpAddr::V6(v6) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return is_non_public_ip(IpAddr::V4(mapped));
            }
            let seg0 = v6.segments()[0];
            let is_ula = (seg0 & 0xfe00) == 0xfc00;
            let is_link_local = (seg0 & 0xffc0) == 0xfe80;
            v6.is_loopback() || v6.is_unspecified() || v6.is_multicast() || is_ula || is_link_local
        }
    }
}

fn strip_ip_brackets(host: &str) -> &str {
    host.trim().trim_start_matches('[').trim_end_matches(']')
}

/// Strict SSRF & DNS-rebinding validator.
/// - Rejects all internal/private/link-local/unspecified/multicast IPs.
/// - Rejects DNS names that resolve to non-public IPs (prevents DNS rebinding).
/// - Allows explicit literal loopback (`127.0.0.1` / `::1`) ONLY for `mtproto`
///   (e.g. external `tg-ws-proxy` on `127.0.0.1:1443`) and rejects self-ports.
pub async fn resolve_safe_upstream(
    protocol: &str,
    server: &str,
    port: u16,
    forbidden_ports: &[u16],
) -> Result<SocketAddr, String> {
    if !security::is_valid_proxy_host(server) || port == 0 {
        return Err("Invalid proxy server or port".to_string());
    }
    if forbidden_ports.contains(&port) {
        return Err("Blocked recursive local proxy port".to_string());
    }

    let clean_host = strip_ip_brackets(server);
    let lower = clean_host.to_ascii_lowercase();
    if lower == "localhost" || lower.ends_with(".localhost") || lower == "ip6-localhost" {
        if protocol == "mtproto" {
            let ip: IpAddr = "127.0.0.1".parse().unwrap();
            return Ok(SocketAddr::new(ip, port));
        }
        return Err("Blocked loopback target for WEB proxy".to_string());
    }

    if let Ok(ip) = clean_host.parse::<IpAddr>() {
        if ip.is_loopback() && protocol == "mtproto" {
            return Ok(SocketAddr::new(ip, port));
        }
        if is_non_public_ip(ip) {
            return Err("Blocked private, loopback, or link-local proxy IP".to_string());
        }
        return Ok(SocketAddr::new(ip, port));
    }

    // Domain name: resolve and forbid DNS rebinding to any private or loopback IP
    let addrs = tokio::time::timeout(DNS_TIMEOUT, tokio::net::lookup_host((clean_host, port)))
        .await
        .map_err(|_| "Proxy DNS resolution timeout".to_string())?
        .map_err(|e| format!("DNS resolution failed: {}", e))?;

    let mut chosen = None;
    for addr in addrs {
        if is_non_public_ip(addr.ip()) {
            return Err("Blocked DNS resolution to private or loopback IP".to_string());
        }
        if chosen.is_none() {
            chosen = Some(addr);
        }
    }

    chosen.ok_or_else(|| "No addresses resolved for proxy host".to_string())
}

fn current_forbidden_ports() -> Vec<u16> {
    let mut ports = Vec::new();
    if let Some(&p) = BRIDGE_PORT.get() {
        ports.push(p);
    }
    if let Some(rp) = crate::proxy_relay::active_relay_port() {
        ports.push(rp);
    }
    ports
}

pub fn ensure_started() -> Option<u16> {
    if let Some(&port) = BRIDGE_PORT.get() {
        return Some(port);
    }

    let _ = bridge_token();
    reload_from_settings();

    let std_listener = std::net::TcpListener::bind("127.0.0.1:0").ok()?;
    let port = std_listener.local_addr().ok()?.port();
    std_listener.set_nonblocking(true).ok()?;

    let _ = BRIDGE_PORT.set(port);

    std::thread::Builder::new()
        .name("eth-tg-proxy-bridge".to_string())
        .spawn(move || {
            let Ok(rt) = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(4)
                .enable_all()
                .build()
            else {
                return;
            };
            rt.block_on(async move {
                let Ok(listener) = TcpListener::from_std(std_listener) else {
                    return;
                };
                loop {
                    let Ok((stream, peer)) = listener.accept().await else {
                        continue;
                    };
                    tokio::spawn(async move {
                        let _ = handle_bridge_client(stream, peer.port(), port).await;
                    });
                }
            });
        })
        .ok()?;

    Some(port)
}

#[derive(Clone, Copy, Debug)]
struct BridgeRequestParams {
    dc_id: u16,
    is_test: bool,
    is_media: bool,
}

fn parse_bridge_request_params(uri: &str) -> Result<BridgeRequestParams, &'static str> {
    let (path, query) = match uri.split_once('?') {
        Some((p, q)) => (p, q),
        None => (uri, ""),
    };

    let dc_str = path.strip_prefix("/dc/").ok_or("Invalid bridge path")?;
    let dc_id = dc_str.parse::<u16>().map_err(|_| "Invalid DC id")?;
    if !(1..=5).contains(&dc_id) {
        return Err("DC id out of range");
    }

    let mut token = None;
    let mut is_test = false;
    let mut is_media = false;
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            match k {
                "token" => token = Some(v),
                "test" => is_test = v == "1" || v.eq_ignore_ascii_case("true"),
                "media" => is_media = v == "1" || v.eq_ignore_ascii_case("true"),
                _ => {}
            }
        }
    }

    let provided = token.ok_or("Missing token")?;
    if !constant_time_eq(provided.as_bytes(), bridge_token().as_bytes()) {
        return Err("Invalid token");
    }

    Ok(BridgeRequestParams {
        dc_id,
        is_test,
        is_media,
    })
}

fn is_allowed_ws_origin(origin: &str) -> bool {
    let lower = origin.trim().to_ascii_lowercase();
    if lower == "app://localhost"
        || lower == "http://app.localhost"
        || lower == "https://app.localhost"
    {
        return true;
    }
    if let Some(port) = crate::protocol::http_server_port() {
        if lower == format!("http://127.0.0.1:{}", port) {
            return true;
        }
    }
    false
}

async fn handle_bridge_client(
    stream: TcpStream,
    peer_port: u16,
    bridge_port: u16,
) -> Result<(), String> {
    if !crate::proxy_relay::is_peer_in_own_process_tree(peer_port, bridge_port) {
        #[cfg(target_os = "linux")]
        eprintln!("[ethernet][tg_bridge] rejected peer_port={}", peer_port);
        return Err("Rejected unauthorized local process connection".to_string());
    }

    let _permit = stream_semaphore()
        .clone()
        .try_acquire_owned()
        .map_err(|_| "Bridge connection limit reached".to_string())?;

    let _ = stream.set_nodelay(true);
    let mut parsed_params: Option<BridgeRequestParams> = None;

    let ws_stream = tokio_tungstenite::accept_hdr_async(stream, |req: &Request, mut resp: Response| {
        if let Some(origin_hdr) = req.headers().get("origin") {
            let ok = origin_hdr
                .to_str()
                .map(is_allowed_ws_origin)
                .unwrap_or(false);
            if !ok {
                let mut err = ErrorResponse::new(Some("Forbidden origin".to_string()));
                *err.status_mut() = StatusCode::FORBIDDEN;
                return Err(err);
            }
        }

        let uri = req.uri().to_string();
        match parse_bridge_request_params(&uri) {
            Ok(p) => parsed_params = Some(p),
            Err(msg) => {
                let mut err = ErrorResponse::new(Some(msg.to_string()));
                *err.status_mut() = StatusCode::FORBIDDEN;
                return Err(err);
            }
        }

        if let Some(proto_hdr) = req.headers().get("sec-websocket-protocol") {
            if let Ok(proto_str) = proto_hdr.to_str() {
                if proto_str.split(',').any(|s| s.trim() == "binary") {
                    resp.headers_mut()
                        .insert("sec-websocket-protocol", HeaderValue::from_static("binary"));
                }
            }
        }

        Ok(resp)
    })
    .await
    .map_err(|e| format!("Local WS accept failed: {}", e))?;

    let params = parsed_params.ok_or_else(|| "Missing request params".to_string())?;
    let active_cfg = active_store()
        .read()
        .ok()
        .and_then(|g| g.clone())
        .ok_or_else(|| "No active MTProto/WEB proxy".to_string())?;

    match active_cfg.protocol.as_str() {
        "mtproto" => bridge_mtproto_session(ws_stream, active_cfg, params).await,
        "webproxy" => bridge_webproxy_session(ws_stream, active_cfg, params).await,
        "tg_ws_bypass" => bridge_tg_ws_bypass_session(ws_stream, active_cfg, params).await,
        other => Err(format!("Unsupported bridge protocol: {}", other)),
    }
}

// ============================================================================
// obfuscated2 Cryptography & Padded/Abridged Framing Helpers
// ============================================================================

const FORBIDDEN_INIT_PREFIXES: [[u8; 4]; 7] = [
    *b"HEAD",
    *b"POST",
    *b"GET ",
    *b"OPTI",
    [0x16, 0x03, 0x01, 0x02],
    [0xdd, 0xdd, 0xdd, 0xdd],
    [0xee, 0xee, 0xee, 0xee],
];

struct Obfuscated2State {
    init_packet: [u8; 64],
    encryptor: Aes256Ctr,
    decryptor: Aes256Ctr,
}

fn encode_signed_dc_id(dc_id: u16, is_test: bool, is_media: bool) -> i16 {
    let base = (dc_id as i16) + if is_test { 10000 } else { 0 };
    if is_media { -base } else { base }
}

fn build_obfuscated2_state(
    secret: Option<&[u8; 16]>,
    protocol_tag: [u8; 4],
    signed_dc_id: i16,
) -> Obfuscated2State {
    let mut init = [0u8; 64];
    loop {
        OsRng.fill_bytes(&mut init);
        if init[0] == 0xef {
            continue;
        }
        let first4 = [init[0], init[1], init[2], init[3]];
        if FORBIDDEN_INIT_PREFIXES.contains(&first4) {
            continue;
        }
        if init[4..8] == [0, 0, 0, 0] {
            continue;
        }
        break;
    }

    init[56..60].copy_from_slice(&protocol_tag);
    if secret.is_some() {
        init[60..62].copy_from_slice(&signed_dc_id.to_le_bytes());
    }

    let mut enc_iv = [0u8; 16];
    enc_iv.copy_from_slice(&init[40..56]);

    let mut rev48 = [0u8; 48];
    rev48.copy_from_slice(&init[8..56]);
    rev48.reverse();

    let mut dec_iv = [0u8; 16];
    dec_iv.copy_from_slice(&rev48[32..48]);

    let (enc_key, dec_key) = if let Some(sec) = secret {
        let mut h_enc = Sha256::new();
        h_enc.update(&init[8..40]);
        h_enc.update(sec);
        let ek: [u8; 32] = h_enc.finalize().into();

        let mut h_dec = Sha256::new();
        h_dec.update(&rev48[0..32]);
        h_dec.update(sec);
        let dk: [u8; 32] = h_dec.finalize().into();
        (ek, dk)
    } else {
        let mut ek = [0u8; 32];
        ek.copy_from_slice(&init[8..40]);
        let mut dk = [0u8; 32];
        dk.copy_from_slice(&rev48[0..32]);
        (ek, dk)
    };

    let mut encryptor = Aes256Ctr::new((&enc_key).into(), (&enc_iv).into());
    let decryptor = Aes256Ctr::new((&dec_key).into(), (&dec_iv).into());

    let mut encrypted = init;
    encryptor.apply_keystream(&mut encrypted);
    init[56..64].copy_from_slice(&encrypted[56..64]);

    Obfuscated2State {
        init_packet: init,
        encryptor,
        decryptor,
    }
}

fn encode_abridged_frame(payload: &[u8]) -> Result<Vec<u8>, String> {
    if payload.is_empty() || payload.len() % 4 != 0 || payload.len() > MAX_MTPROTO_FRAME_BYTES {
        return Err("Invalid abridged payload length".to_string());
    }
    let words = payload.len() >> 2;
    let mut out = Vec::with_capacity(4 + payload.len());
    if words < 127 {
        out.push(words as u8);
    } else {
        out.push(0x7f);
        out.push((words & 0xff) as u8);
        out.push(((words >> 8) & 0xff) as u8);
        out.push(((words >> 16) & 0xff) as u8);
    }
    out.extend_from_slice(payload);
    Ok(out)
}

/// Extracts complete Abridged MTProto payloads from an incoming WebSocket byte buffer,
/// draining consumed bytes and leaving partial tail bytes intact.
fn drain_abridged_payloads(buf: &mut Vec<u8>) -> Result<Vec<Vec<u8>>, String> {
    let mut payloads = Vec::new();
    let mut offset = 0usize;

    while offset < buf.len() {
        let first = buf[offset];
        let (header_len, words) = if first < 0x7f {
            (1usize, first as usize)
        } else {
            if offset + 4 > buf.len() {
                break;
            }
            let w = (buf[offset + 1] as usize)
                | ((buf[offset + 2] as usize) << 8)
                | ((buf[offset + 3] as usize) << 16);
            (4usize, w)
        };

        let payload_len = words
            .checked_mul(4)
            .ok_or_else(|| "Abridged frame overflow".to_string())?;
        if payload_len == 0 || payload_len > MAX_MTPROTO_FRAME_BYTES {
            return Err("Invalid abridged frame size".to_string());
        }

        if offset + header_len + payload_len > buf.len() {
            break;
        }

        let start = offset + header_len;
        let end = start + payload_len;
        payloads.push(buf[start..end].to_vec());
        offset = end;
    }

    if offset > 0 {
        buf.drain(..offset);
    }

    Ok(payloads)
}

/// Strips 0..15 random tail bytes added by MTProto PaddedIntermediate (`0xdddddddd`).
fn strip_padded_intermediate_padding(raw: &[u8]) -> Result<&[u8], String> {
    if raw.len() < 4 || raw.len() > MAX_MTPROTO_FRAME_BYTES {
        return Err("Invalid padded intermediate frame length".to_string());
    }
    if raw.len() < 20 {
        // 4-byte transport error code (negative i32) + optional random pad
        return Ok(&raw[..4]);
    }
    // Unencrypted MTProto message starts with auth_key_id == 0 (8 zero bytes),
    // followed by msg_id (8B), msg_len (4B LE), then message body.
    if raw[..8] == [0u8; 8] {
        let msg_len = u32::from_le_bytes([raw[16], raw[17], raw[18], raw[19]]) as usize;
        let exact = 20usize
            .checked_add(msg_len)
            .ok_or_else(|| "MTProto unencrypted message length overflow".to_string())?;
        if exact <= raw.len() && raw.len() - exact <= 15 && exact % 4 == 0 {
            return Ok(&raw[..exact]);
        }
    }
    // Encrypted MTProto 2.0: auth_key_id (8B) + msg_key (16B) + N*16B ciphertext.
    if raw.len() >= 24 {
        let pad = (raw.len() - 24) % 16;
        return Ok(&raw[..raw.len() - pad]);
    }
    Err("Malformed padded intermediate payload".to_string())
}

// ============================================================================
// Fake-TLS (`ee`) ClientHello / ServerHello Authentication & TLS Framing
// ============================================================================

fn build_faketls_client_hello(secret: &[u8; 16], domain: &str, now_secs: u32) -> (Vec<u8>, [u8; 32]) {
    let mut ext = Vec::with_capacity(384);

    // Extension: GREASE
    ext.extend_from_slice(&[0x0a, 0x0a, 0x00, 0x00]);

    // Extension: server_name (0x0000)
    let domain_bytes = domain.as_bytes();
    let sni_name_len = domain_bytes.len() as u16;
    let sni_list_len = sni_name_len + 3;
    let sni_ext_len = sni_list_len + 2;
    ext.extend_from_slice(&0x0000u16.to_be_bytes());
    ext.extend_from_slice(&sni_ext_len.to_be_bytes());
    ext.extend_from_slice(&sni_list_len.to_be_bytes());
    ext.push(0x00); // host_name
    ext.extend_from_slice(&sni_name_len.to_be_bytes());
    ext.extend_from_slice(domain_bytes);

    // Extension: extended_master_secret (0x0017) & renegotiation_info (0xff01)
    ext.extend_from_slice(&[0x00, 0x17, 0x00, 0x00]);
    ext.extend_from_slice(&[0xff, 0x01, 0x00, 0x01, 0x00]);

    // Extension: supported_groups (0x000a)
    ext.extend_from_slice(&[
        0x00, 0x0a, 0x00, 0x0a, 0x00, 0x08, 0x2a, 0x2a, 0x00, 0x1d, 0x00, 0x17, 0x00, 0x18,
    ]);

    // Extension: ec_point_formats (0x000b)
    ext.extend_from_slice(&[0x00, 0x0b, 0x00, 0x02, 0x01, 0x00]);

    // Extension: session_ticket (0x0023)
    ext.extend_from_slice(&[0x00, 0x23, 0x00, 0x00]);

    // Extension: ALPN (0x0010): h2, http/1.1
    ext.extend_from_slice(&[
        0x00, 0x10, 0x00, 0x0e, 0x00, 0x0c, 0x02, b'h', b'2', 0x08, b'h', b't', b't', b'p', b'/',
        b'1', b'.', b'1',
    ]);

    // Extension: status_request (0x0005)
    ext.extend_from_slice(&[0x00, 0x05, 0x00, 0x05, 0x01, 0x00, 0x00, 0x00, 0x00]);

    // Extension: signature_algorithms (0x000d)
    ext.extend_from_slice(&[
        0x00, 0x0d, 0x00, 0x12, 0x00, 0x10, 0x04, 0x03, 0x08, 0x04, 0x04, 0x01, 0x05, 0x03, 0x08,
        0x05, 0x05, 0x01, 0x08, 0x06, 0x06, 0x01,
    ]);

    // Extension: supported_versions (0x002b)
    ext.extend_from_slice(&[0x00, 0x2b, 0x00, 0x07, 0x06, 0x6a, 0x6a, 0x03, 0x04, 0x03, 0x03]);

    // Extension: psk_key_exchange_modes (0x002d)
    ext.extend_from_slice(&[0x00, 0x2d, 0x00, 0x02, 0x01, 0x01]);

    // Extension: key_share (0x0033) with valid Curve25519 public key
    let eph = EphemeralSecret::random_from_rng(OsRng);
    let pub_key = PublicKey::from(&eph);
    let mut ks_entries = Vec::with_capacity(42);
    // GREASE key share (0x2a2a, 1B)
    ks_entries.extend_from_slice(&[0x2a, 0x2a, 0x00, 0x01, 0x00]);
    // X25519 (0x001d, 32B)
    ks_entries.extend_from_slice(&[0x00, 0x1d, 0x00, 0x20]);
    ks_entries.extend_from_slice(pub_key.as_bytes());
    let ks_list_len = ks_entries.len() as u16;
    let ks_ext_len = ks_list_len + 2;
    ext.extend_from_slice(&0x0033u16.to_be_bytes());
    ext.extend_from_slice(&ks_ext_len.to_be_bytes());
    ext.extend_from_slice(&ks_list_len.to_be_bytes());
    ext.extend_from_slice(&ks_entries);

    // Trailing GREASE + padding extension (0x0015) to hit 512-byte handshake record payload
    let mut session_id = [0u8; 32];
    OsRng.fill_bytes(&mut session_id);

    let cipher_suites: [u8; 26] = [
        0x1a, 0x1a, // GREASE
        0x13, 0x01, // TLS_AES_128_GCM_SHA256
        0x13, 0x02, // TLS_AES_256_GCM_SHA384
        0x13, 0x03, // TLS_CHACHA20_POLY1305_SHA256
        0xc0, 0x2b, // ECDHE_ECDSA_WITH_AES_128_GCM_SHA256
        0xc0, 0x2f, // ECDHE_RSA_WITH_AES_128_GCM_SHA256
        0xc0, 0x2c, // ECDHE_ECDSA_WITH_AES_256_GCM_SHA384
        0xc0, 0x30, // ECDHE_RSA_WITH_AES_256_GCM_SHA384
        0xcc, 0xa9, // ECDHE_ECDSA_WITH_CHACHA20_POLY1305_SHA256
        0xcc, 0xa8, // ECDHE_RSA_WITH_CHACHA20_POLY1305_SHA256
        0xc0, 0x13, // ECDHE_RSA_WITH_AES_128_CBC_SHA
        0xc0, 0x14, // ECDHE_RSA_WITH_AES_256_CBC_SHA
        0x00, 0x9c, // RSA_WITH_AES_128_GCM_SHA256
    ];

    // Fixed ClientHello handshake body before extensions_len (2 bytes):
    // hs_hdr(4) + ver(2) + random(32) + sid_len(1) + sid(32) + cs_len(2) + cs(26) + comp_len(1) + comp(1) + ext_len(2) = 103
    let base_hs_len = 4 + 2 + 32 + 1 + 32 + 2 + cipher_suites.len() + 1 + 1 + 2;
    let current_payload = base_hs_len + ext.len();
    if current_payload + 4 <= 512 {
        let pad_bytes = 512 - current_payload - 4;
        ext.extend_from_slice(&0x0015u16.to_be_bytes());
        ext.extend_from_slice(&(pad_bytes as u16).to_be_bytes());
        ext.resize(ext.len() + pad_bytes, 0x00);
    }

    let hs_body_len = (2 + 32 + 1 + 32 + 2 + cipher_suites.len() + 2 + 2 + ext.len()) as u32;
    let rec_len = (4 + hs_body_len) as u16;

    let mut pkt = Vec::with_capacity(5 + rec_len as usize);
    pkt.extend_from_slice(&[0x16, 0x03, 0x01]);
    pkt.extend_from_slice(&rec_len.to_be_bytes());
    pkt.push(0x01); // ClientHello
    pkt.push(((hs_body_len >> 16) & 0xff) as u8);
    pkt.push(((hs_body_len >> 8) & 0xff) as u8);
    pkt.push((hs_body_len & 0xff) as u8);
    pkt.extend_from_slice(&[0x03, 0x03]); // legacy TLS 1.2
    pkt.extend_from_slice(&[0u8; 32]); // zeroed random for HMAC computation
    pkt.push(32);
    pkt.extend_from_slice(&session_id);
    pkt.extend_from_slice(&(cipher_suites.len() as u16).to_be_bytes());
    pkt.extend_from_slice(&cipher_suites);
    pkt.extend_from_slice(&[0x01, 0x00]); // null compression
    pkt.extend_from_slice(&(ext.len() as u16).to_be_bytes());
    pkt.extend_from_slice(&ext);

    let mut mac = <HmacSha256 as Mac>::new_from_slice(secret)
        .expect("HMAC accepts arbitrary key length");
    mac.update(&pkt);
    let mut client_random: [u8; 32] = mac.finalize().into_bytes().into();
    let ts_bytes = now_secs.to_le_bytes();
    for i in 0..4 {
        client_random[28 + i] ^= ts_bytes[i];
    }
    pkt[11..43].copy_from_slice(&client_random);

    (pkt, client_random)
}

async fn read_tls_record<R: AsyncRead + Unpin>(reader: &mut R) -> Result<(u8, [u8; 5], Vec<u8>), String> {
    let mut hdr = [0u8; 5];
    tokio::time::timeout(CONNECT_TIMEOUT, reader.read_exact(&mut hdr))
        .await
        .map_err(|_| "TLS record header read timeout".to_string())?
        .map_err(|e| format!("TLS record read error: {}", e))?;

    let len = u16::from_be_bytes([hdr[3], hdr[4]]) as usize;
    if len > 32768 {
        return Err("TLS record exceeds 32 KiB limit".to_string());
    }
    let mut payload = vec![0u8; len];
    if len > 0 {
        tokio::time::timeout(CONNECT_TIMEOUT, reader.read_exact(&mut payload))
            .await
            .map_err(|_| "TLS record body read timeout".to_string())?
            .map_err(|e| format!("TLS record body error: {}", e))?;
    }
    Ok((hdr[0], hdr, payload))
}

struct FakeTlsStream {
    inner: TcpStream,
    read_buf: Vec<u8>,
}

impl FakeTlsStream {
    async fn connect(addr: SocketAddr, secret: &[u8; 16], domain: &str) -> Result<Self, String> {
        let mut tcp = tokio::time::timeout(CONNECT_TIMEOUT, TcpStream::connect(addr))
            .await
            .map_err(|_| "MTProto Fake-TLS TCP connect timeout".to_string())?
            .map_err(|e| format!("MTProto TCP connect error: {}", e))?;
        let _ = tcp.set_nodelay(true);

        let now_secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as u32;
        let (client_hello, client_random) = build_faketls_client_hello(secret, domain, now_secs);

        tokio::time::timeout(CONNECT_TIMEOUT, tcp.write_all(&client_hello))
            .await
            .map_err(|_| "Fake-TLS ClientHello write timeout".to_string())?
            .map_err(|e| e.to_string())?;

        // Read ServerHello + optional ChangeCipherSpec + ApplicationData
        let (rec_type, hdr0, mut payload0) = read_tls_record(&mut tcp).await?;
        if rec_type != 0x16 || payload0.len() < 38 || payload0[0] != 0x02 {
            return Err("Fake-TLS server did not respond with ServerHello".to_string());
        }

        let mut server_random = [0u8; 32];
        server_random.copy_from_slice(&payload0[6..38]);
        payload0[6..38].fill(0);

        let mut verify_transcript = Vec::with_capacity(512);
        verify_transcript.extend_from_slice(&client_random);
        verify_transcript.extend_from_slice(&hdr0);
        verify_transcript.extend_from_slice(&payload0);

        loop {
            let (rt, hdr, body) = read_tls_record(&mut tcp).await?;
            verify_transcript.extend_from_slice(&hdr);
            verify_transcript.extend_from_slice(&body);
            if rt == 0x17 {
                break;
            }
            if rt != 0x14 && rt != 0x16 {
                return Err(format!("Unexpected TLS record type 0x{:02x} in ServerHello", rt));
            }
        }

        let mut mac = <HmacSha256 as Mac>::new_from_slice(secret)
            .expect("HMAC accepts arbitrary key length");
        mac.update(&verify_transcript);
        let expected_random: [u8; 32] = mac.finalize().into_bytes().into();
        if !constant_time_eq(&expected_random, &server_random) {
            return Err("Fake-TLS server authentication HMAC mismatch".to_string());
        }

        // Send TLS 1.3 dummy ChangeCipherSpec before encrypted ApplicationData
        tcp.write_all(&[0x14, 0x03, 0x03, 0x00, 0x01, 0x01])
            .await
            .map_err(|e| e.to_string())?;

        Ok(Self {
            inner: tcp,
            read_buf: Vec::with_capacity(4096),
        })
    }

    async fn write_tls_app_data(&mut self, data: &[u8]) -> Result<(), String> {
        for chunk in data.chunks(MAX_TLS_RECORD_PAYLOAD) {
            let mut rec = Vec::with_capacity(5 + chunk.len());
            rec.extend_from_slice(&[0x17, 0x03, 0x03]);
            rec.extend_from_slice(&(chunk.len() as u16).to_be_bytes());
            rec.extend_from_slice(chunk);
            self.inner
                .write_all(&rec)
                .await
                .map_err(|e| format!("Fake-TLS write error: {}", e))?;
        }
        Ok(())
    }

    async fn read_tls_exact(&mut self, n: usize) -> Result<Vec<u8>, String> {
        while self.read_buf.len() < n {
            let mut hdr = [0u8; 5];
            self.inner
                .read_exact(&mut hdr)
                .await
                .map_err(|e| format!("Fake-TLS read header error: {}", e))?;
            let len = u16::from_be_bytes([hdr[3], hdr[4]]) as usize;
            if len > 24576 {
                return Err("Fake-TLS record too large".to_string());
            }
            let mut payload = vec![0u8; len];
            if len > 0 {
                self.inner
                    .read_exact(&mut payload)
                    .await
                    .map_err(|e| format!("Fake-TLS read payload error: {}", e))?;
            }
            match hdr[0] {
                0x17 => self.read_buf.extend_from_slice(&payload),
                0x14 => continue, // ChangeCipherSpec
                0x15 => return Err("Fake-TLS peer sent TLS Alert".to_string()),
                other => return Err(format!("Unexpected TLS record 0x{:02x}", other)),
            }
        }
        let out: Vec<u8> = self.read_buf.drain(..n).collect();
        Ok(out)
    }
}

enum MtprotoStream {
    PlainTcp(TcpStream),
    FakeTls(FakeTlsStream),
}

impl MtprotoStream {
    async fn write_encrypted(
        &mut self,
        enc: &mut Aes256Ctr,
        raw: &[u8],
    ) -> Result<(), String> {
        let mut cipher = raw.to_vec();
        enc.apply_keystream(&mut cipher);
        self.write_raw(&cipher).await
    }

    async fn write_raw(&mut self, bytes: &[u8]) -> Result<(), String> {
        match self {
            Self::PlainTcp(tcp) => tcp.write_all(bytes).await.map_err(|e| e.to_string()),
            Self::FakeTls(ftls) => ftls.write_tls_app_data(bytes).await,
        }
    }

    async fn read_decrypted(&mut self, dec: &mut Aes256Ctr, n: usize) -> Result<Vec<u8>, String> {
        let mut buf = match self {
            Self::PlainTcp(tcp) => {
                let mut v = vec![0u8; n];
                tcp.read_exact(&mut v).await.map_err(|e| e.to_string())?;
                v
            }
            Self::FakeTls(ftls) => ftls.read_tls_exact(n).await?,
        };
        dec.apply_keystream(&mut buf);
        Ok(buf)
    }
}

async fn connect_mtproto_upstream(
    cfg: &ActiveTgProxy,
    params: BridgeRequestParams,
) -> Result<(MtprotoStream, MtprotoSecretMode, Aes256Ctr, Aes256Ctr), String> {
    let secret_str = cfg
        .secret
        .as_deref()
        .ok_or_else(|| "MTProto secret is missing".to_string())?;
    let (_, mode) = parse_mtproto_secret_bytes(secret_str)?;
    let forbidden = current_forbidden_ports();
    let addr = resolve_safe_upstream("mtproto", &cfg.server, cfg.port, &forbidden).await?;

    let mut stream = match &mode {
        MtprotoSecretMode::Plain { .. } | MtprotoSecretMode::Padded { .. } => {
            let tcp = tokio::time::timeout(CONNECT_TIMEOUT, TcpStream::connect(addr))
                .await
                .map_err(|_| "MTProto TCP connect timeout".to_string())?
                .map_err(|e| format!("MTProto TCP connect error: {}", e))?;
            let _ = tcp.set_nodelay(true);
            MtprotoStream::PlainTcp(tcp)
        }
        MtprotoSecretMode::FakeTls { secret, domain } => {
            let ftls = FakeTlsStream::connect(addr, secret, domain).await?;
            MtprotoStream::FakeTls(ftls)
        }
    };

    let tag = match &mode {
        MtprotoSecretMode::Plain { .. } => [0xef, 0xef, 0xef, 0xef],
        MtprotoSecretMode::Padded { .. } | MtprotoSecretMode::FakeTls { .. } => {
            [0xdd, 0xdd, 0xdd, 0xdd]
        }
    };
    let signed_dc = encode_signed_dc_id(params.dc_id, params.is_test, params.is_media);
    let state = build_obfuscated2_state(Some(mode.secret_bytes()), tag, signed_dc);

    stream.write_raw(&state.init_packet).await?;
    Ok((stream, mode, state.encryptor, state.decryptor))
}

async fn bridge_mtproto_session(
    ws_stream: tokio_tungstenite::WebSocketStream<TcpStream>,
    cfg: ActiveTgProxy,
    params: BridgeRequestParams,
) -> Result<(), String> {
    let (mut upstream, mode, mut enc, mut dec) = connect_mtproto_upstream(&cfg, params).await?;
    let (mut ws_write, mut ws_read) = ws_stream.split();
    let is_padded = !matches!(mode, MtprotoSecretMode::Plain { .. });

    let (up_tx, mut up_rx) = mpsc::channel::<Vec<u8>>(64);
    let (down_tx, mut down_rx) = mpsc::channel::<Vec<u8>>(64);

    let ws_writer_task = tokio::spawn(async move {
        while let Some(frame) = down_rx.recv().await {
            if ws_write.send(Message::Binary(frame)).await.is_err() {
                break;
            }
        }
        let _ = ws_write.close().await;
    });

    let ws_reader_task = tokio::spawn(async move {
        let mut pending = Vec::new();
        while let Some(msg_res) = ws_read.next().await {
            match msg_res {
                Ok(Message::Binary(bytes)) => {
                    pending.extend_from_slice(&bytes);
                    match drain_abridged_payloads(&mut pending) {
                        Ok(payloads) => {
                            for p in payloads {
                                if up_tx.send(p).await.is_err() {
                                    return;
                                }
                            }
                        }
                        Err(_) => break,
                    }
                }
                Ok(Message::Close(_)) | Err(_) => break,
                _ => {}
            }
        }
    });

    loop {
        if is_padded {
            let mut len_hdr = [0u8; 4];
            tokio::select! {
                maybe_payload = up_rx.recv() => {
                    let Some(payload) = maybe_payload else { break };
                    let pad_len: usize = OsRng.gen_range(0..16);
                    let total_len = payload.len() + pad_len;
                    let mut out = Vec::with_capacity(4 + total_len);
                    out.extend_from_slice(&(total_len as u32).to_le_bytes());
                    out.extend_from_slice(&payload);
                    if pad_len > 0 {
                        let start = out.len();
                        out.resize(start + pad_len, 0);
                        OsRng.fill_bytes(&mut out[start..]);
                    }
                    if upstream.write_encrypted(&mut enc, &out).await.is_err() {
                        break;
                    }
                }
                read_hdr = upstream.read_decrypted(&mut dec, 4) => {
                    let Ok(hdr) = read_hdr else { break };
                    len_hdr.copy_from_slice(&hdr);
                    let total_len = u32::from_le_bytes(len_hdr) as usize;
                    if total_len < 4 || total_len > MAX_MTPROTO_FRAME_BYTES {
                        break;
                    }
                    let Ok(body) = upstream.read_decrypted(&mut dec, total_len).await else {
                        break;
                    };
                    let Ok(clean_payload) = strip_padded_intermediate_padding(&body) else {
                        break;
                    };
                    let Ok(abridged) = encode_abridged_frame(clean_payload) else {
                        break;
                    };
                    if down_tx.send(abridged).await.is_err() {
                        break;
                    }
                }
            }
        } else {
            tokio::select! {
                maybe_payload = up_rx.recv() => {
                    let Some(payload) = maybe_payload else { break };
                    let Ok(abridged) = encode_abridged_frame(&payload) else { break };
                    if upstream.write_encrypted(&mut enc, &abridged).await.is_err() {
                        break;
                    }
                }
                first_byte_res = upstream.read_decrypted(&mut dec, 1) => {
                    let Ok(fb) = first_byte_res else { break };
                    let words = if fb[0] < 0x7f {
                        fb[0] as usize
                    } else {
                        let Ok(lb) = upstream.read_decrypted(&mut dec, 3).await else { break };
                        (lb[0] as usize) | ((lb[1] as usize) << 8) | ((lb[2] as usize) << 16)
                    };
                    let payload_len = words * 4;
                    if payload_len == 0 || payload_len > MAX_MTPROTO_FRAME_BYTES {
                        break;
                    }
                    let Ok(payload) = upstream.read_decrypted(&mut dec, payload_len).await else {
                        break;
                    };
                    let Ok(abridged) = encode_abridged_frame(&payload) else {
                        break;
                    };
                    if down_tx.send(abridged).await.is_err() {
                        break;
                    }
                }
            }
        }
    }

    drop(down_tx);
    let _ = ws_reader_task.abort();
    let _ = ws_writer_task.await;
    Ok(())
}

// ============================================================================
// WEB Proxy (`webproxy`: tproxy-server Bridge + Verified Direct WSS Relay)
// ============================================================================

fn build_verified_tls_connector() -> Result<TlsConnector, String> {
    TlsConnector::builder()
        .min_protocol_version(Some(Protocol::Tlsv12))
        .build()
        .map_err(|e| format!("TLS connector init error: {}", e))
}

fn encode_tproxy_frame(frame_type: u8, stream_id: u32, payload: &[u8]) -> Vec<u8> {
    let sid = stream_id & 0x00ff_ffff;
    let mut out = Vec::with_capacity(8 + payload.len());
    out.push(frame_type);
    out.push(((sid >> 16) & 0xff) as u8);
    out.push(((sid >> 8) & 0xff) as u8);
    out.push((sid & 0xff) as u8);
    out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    out.extend_from_slice(payload);
    out
}

fn decode_tproxy_frames(batch: &[u8]) -> Result<Vec<(u8, u32, Vec<u8>)>, String> {
    let mut frames = Vec::new();
    let mut off = 0usize;
    while off < batch.len() {
        if off + 8 > batch.len() {
            return Err("Truncated WEB proxy frame header".to_string());
        }
        let frame_type = batch[off];
        let stream_id = ((batch[off + 1] as u32) << 16)
            | ((batch[off + 2] as u32) << 8)
            | (batch[off + 3] as u32);
        let len = u32::from_be_bytes([batch[off + 4], batch[off + 5], batch[off + 6], batch[off + 7]])
            as usize;
        if len > MAX_WEBPROXY_FRAME_BYTES {
            return Err("WEB proxy frame exceeds 1 MiB limit".to_string());
        }
        if off + 8 + len > batch.len() {
            return Err("Truncated WEB proxy frame payload".to_string());
        }
        frames.push((frame_type, stream_id, batch[off + 8..off + 8 + len].to_vec()));
        off += 8 + len;
    }
    Ok(frames)
}

async fn read_http_response<S: AsyncRead + Unpin>(
    stream: &mut S,
) -> Result<(u16, Vec<(String, String)>, Vec<u8>), String> {
    let mut buf = Vec::with_capacity(4096);
    let mut chunk = [0u8; 2048];
    let header_end;
    loop {
        if buf.len() > 128 * 1024 {
            return Err("HTTP response headers too large".to_string());
        }
        let n = tokio::time::timeout(CONNECT_TIMEOUT, stream.read(&mut chunk))
            .await
            .map_err(|_| "HTTPS read timeout".to_string())?
            .map_err(|e| format!("HTTPS read error: {}", e))?;
        if n == 0 {
            return Err("Unexpected EOF reading HTTP headers".to_string());
        }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            header_end = pos + 4;
            break;
        }
    }

    let head_str = String::from_utf8_lossy(&buf[..header_end - 4]);
    let mut lines = head_str.split("\r\n");
    let status_line = lines.next().unwrap_or("");
    let status_code = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .ok_or_else(|| format!("Invalid HTTP status line: {}", status_line))?;

    let mut headers = Vec::new();
    let mut content_length: Option<usize> = None;
    let mut is_chunked = false;
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            let key_lower = k.trim().to_ascii_lowercase();
            let val = v.trim().to_string();
            if key_lower == "content-length" {
                content_length = val.parse::<usize>().ok();
            } else if key_lower == "transfer-encoding" && val.to_ascii_lowercase().contains("chunked") {
                is_chunked = true;
            }
            headers.push((key_lower, val));
        }
    }

    let mut body = buf[header_end..].to_vec();
    if let Some(cl) = content_length {
        if cl > 2 * 1024 * 1024 {
            return Err("HTTP response body exceeds 2 MiB".to_string());
        }
        while body.len() < cl {
            let n = tokio::time::timeout(CONNECT_TIMEOUT, stream.read(&mut chunk))
                .await
                .map_err(|_| "HTTPS body timeout".to_string())?
                .map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            body.extend_from_slice(&chunk[..n]);
        }
        body.truncate(cl);
    } else if is_chunked {
        let mut raw_chunked = std::mem::take(&mut body);
        let mut decoded = Vec::new();
        loop {
            while !raw_chunked.windows(2).any(|w| w == b"\r\n") {
                let n = tokio::time::timeout(CONNECT_TIMEOUT, stream.read(&mut chunk))
                    .await
                    .map_err(|_| "Chunked size timeout".to_string())?
                    .map_err(|e| e.to_string())?;
                if n == 0 || raw_chunked.len() > 2 * 1024 * 1024 {
                    break;
                }
                raw_chunked.extend_from_slice(&chunk[..n]);
            }
            let Some(crlf) = raw_chunked.windows(2).position(|w| w == b"\r\n") else {
                break;
            };
            let size_hex = String::from_utf8_lossy(&raw_chunked[..crlf]);
            let size_clean = size_hex.split(';').next().unwrap_or("").trim();
            let c_len = usize::from_str_radix(size_clean, 16).unwrap_or(0);
            raw_chunked.drain(..crlf + 2);
            if c_len == 0 {
                break;
            }
            if decoded.len() + c_len > 2 * 1024 * 1024 {
                return Err("Chunked response exceeds 2 MiB".to_string());
            }
            while raw_chunked.len() < c_len + 2 {
                let n = tokio::time::timeout(CONNECT_TIMEOUT, stream.read(&mut chunk))
                    .await
                    .map_err(|_| "Chunked body timeout".to_string())?
                    .map_err(|e| e.to_string())?;
                if n == 0 {
                    break;
                }
                raw_chunked.extend_from_slice(&chunk[..n]);
            }
            if raw_chunked.len() < c_len {
                break;
            }
            decoded.extend_from_slice(&raw_chunked[..c_len]);
            let drain_len = (c_len + 2).min(raw_chunked.len());
            raw_chunked.drain(..drain_len);
        }
        body = decoded;
    }

    Ok((status_code, headers, body))
}

fn extract_bootstrap_token_from_response(
    headers: &[(String, String)],
    body: &[u8],
    fallback_cap: &str,
) -> String {
    for (k, v) in headers {
        if k == "x-bootstrap-token" || k == "x-tproxy-bootstrap" {
            let t = v.trim();
            if !t.is_empty() && t.len() <= 512 {
                return t.to_string();
            }
        }
    }

    let text = String::from_utf8_lossy(body);
    if let Ok(json_val) = serde_json::from_str::<serde_json::Value>(&text) {
        for key in ["bootstrapToken", "bootstrap_token", "bootstrap", "token"] {
            if let Some(tok) = json_val.get(key).and_then(|v| v.as_str()) {
                let t = tok.trim();
                if !t.is_empty() && t.len() <= 512 {
                    return t.to_string();
                }
            }
        }
    }

    // Search common quoted key patterns in tproxy-server bridge HTML
    for needle in [
        "bootstrapToken",
        "bootstrap_token",
        "BOOTSTRAP_TOKEN",
        "\"bootstrap\"",
        "tproxyBootstrap",
    ] {
        if let Some(idx) = text.find(needle) {
            let tail = &text[idx + needle.len()..];
            if let Some(q1) = tail.find(['"', '\'']) {
                let quote_ch = tail.as_bytes()[q1] as char;
                let after = &tail[q1 + 1..];
                if let Some(q2) = after.find(quote_ch) {
                    let cand = after[..q2].trim();
                    if cand.len() >= 16
                        && cand.len() <= 512
                        && cand
                            .chars()
                            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
                    {
                        return cand.to_string();
                    }
                }
            }
        }
    }

    fallback_cap.to_string()
}

fn format_host_header(server: &str, port: u16) -> String {
    if port == 443 {
        server.to_string()
    } else {
        format!("{}:{}", server, port)
    }
}

async fn open_verified_tls_stream(
    addr: SocketAddr,
    sni_host: &str,
) -> Result<tokio_native_tls::TlsStream<TcpStream>, String> {
    let tcp = tokio::time::timeout(CONNECT_TIMEOUT, TcpStream::connect(addr))
        .await
        .map_err(|_| "WEB proxy TLS TCP connect timeout".to_string())?
        .map_err(|e| format!("WEB proxy TCP error: {}", e))?;
    let _ = tcp.set_nodelay(true);

    let tls = TokioTlsConnector::from(build_verified_tls_connector()?);
    let clean_sni = strip_ip_brackets(sni_host);
    tokio::time::timeout(CONNECT_TIMEOUT, tls.connect(clean_sni, tcp))
        .await
        .map_err(|_| "WEB proxy TLS handshake timeout".to_string())?
        .map_err(|e| format!("WEB proxy TLS verification failed: {}", e))
}

struct TproxySessionInfo {
    session_token: String,
    base_prefix: String,
}

async fn establish_tproxy_session(
    addr: SocketAddr,
    cfg: &ActiveTgProxy,
    cap: &str,
) -> Result<TproxySessionInfo, String> {
    let base_prefix = cfg
        .path
        .as_deref()
        .unwrap_or("")
        .trim_end_matches('/')
        .to_string();
    let host_hdr = format_host_header(&cfg.server, cfg.port);

    // 1. GET /?bridge=<cap>
    let mut tls1 = open_verified_tls_stream(addr, &cfg.server).await?;
    let bridge_uri = if base_prefix.is_empty() {
        format!("/?bridge={}", cap)
    } else {
        format!("{}/?bridge={}", base_prefix, cap)
    };
    let req1 = format!(
        "GET {} HTTP/1.1\r\nHost: {}\r\nUser-Agent: Mozilla/5.0\r\nAccept: text/html,application/json\r\nConnection: close\r\n\r\n",
        bridge_uri, host_hdr
    );
    tls1.write_all(req1.as_bytes()).await.map_err(|e| e.to_string())?;
    let (status1, headers1, body1) = read_http_response(&mut tls1).await?;
    if !(200..400).contains(&status1) {
        return Err(format!("WEB proxy rejected bridge capability ({})", status1));
    }
    let bootstrap = extract_bootstrap_token_from_response(&headers1, &body1, cap);

    // 2. POST /api/v1/session with Authorization: Bearer <bootstrap> and HELLO frame
    let mut tls2 = open_verified_tls_stream(addr, &cfg.server).await?;
    let hello_frame = encode_tproxy_frame(FRAME_HELLO, 0, &[0x01]);
    let session_uri = format!("{}/api/v1/session", base_prefix);
    let req2 = format!(
        "POST {} HTTP/1.1\r\nHost: {}\r\nAuthorization: Bearer {}\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        session_uri,
        host_hdr,
        bootstrap,
        hello_frame.len()
    );
    tls2.write_all(req2.as_bytes()).await.map_err(|e| e.to_string())?;
    tls2.write_all(&hello_frame).await.map_err(|e| e.to_string())?;

    let (status2, headers2, body2) = read_http_response(&mut tls2).await?;
    if status2 != 200 {
        return Err(format!("WEB proxy session init failed ({})", status2));
    }

    let session_token = headers2
        .iter()
        .find(|(k, _)| k == "x-session-token")
        .map(|(_, v)| v.trim().to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "WEB proxy omitted X-Session-Token header".to_string())?;

    let frames = decode_tproxy_frames(&body2)?;
    if !frames.iter().any(|(ft, sid, _)| *ft == FRAME_WELCOME && *sid == 0) {
        return Err("WEB proxy session did not return WELCOME frame".to_string());
    }

    Ok(TproxySessionInfo {
        session_token,
        base_prefix,
    })
}

async fn connect_verified_wss(
    addr: SocketAddr,
    sni_host: &str,
    wss_url: &str,
    extra_headers: &[(&str, &str)],
) -> Result<tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<TcpStream>>, String>
{
    let tcp = tokio::time::timeout(CONNECT_TIMEOUT, TcpStream::connect(addr))
        .await
        .map_err(|_| "WSS TCP connect timeout".to_string())?
        .map_err(|e| format!("WSS TCP error: {}", e))?;
    let _ = tcp.set_nodelay(true);

    let parsed: tokio_tungstenite::tungstenite::http::Uri = wss_url
        .parse()
        .map_err(|_| "Invalid upstream WSS URL".to_string())?;

    let mut req_builder = tokio_tungstenite::tungstenite::http::Request::builder()
        .uri(parsed)
        .header("Host", sni_host)
        .header("Connection", "Upgrade")
        .header("Upgrade", "websocket")
        .header("Sec-WebSocket-Version", "13")
        .header(
            "Sec-WebSocket-Key",
            tokio_tungstenite::tungstenite::handshake::client::generate_key(),
        );

    for &(k, v) in extra_headers {
        req_builder = req_builder.header(k, v);
    }

    let request = req_builder
        .body(())
        .map_err(|e| format!("WSS request build error: {}", e))?;

    let tls = build_verified_tls_connector()?;
    let (ws, _) = tokio::time::timeout(
        CONNECT_TIMEOUT,
        tokio_tungstenite::client_async_tls_with_config(
            request,
            tcp,
            None,
            Some(Connector::NativeTls(tls)),
        ),
    )
    .await
    .map_err(|_| "WSS handshake timeout".to_string())?
    .map_err(|e| format!("WSS handshake failed: {}", e))?;

    Ok(ws)
}

async fn bridge_webproxy_session(
    ws_local: tokio_tungstenite::WebSocketStream<TcpStream>,
    cfg: ActiveTgProxy,
    params: BridgeRequestParams,
) -> Result<(), String> {
    let forbidden = current_forbidden_ports();
    let addr = resolve_safe_upstream("webproxy", &cfg.server, cfg.port, &forbidden).await?;

    if let Some(sec_str) = cfg.secret.as_deref() {
        bridge_webproxy_tproxy(ws_local, &cfg, addr, sec_str, params).await
    } else {
        bridge_webproxy_direct_wss(ws_local, &cfg, addr, params).await
    }
}

async fn bridge_webproxy_tproxy(
    ws_local: tokio_tungstenite::WebSocketStream<TcpStream>,
    cfg: &ActiveTgProxy,
    addr: SocketAddr,
    secret_str: &str,
    params: BridgeRequestParams,
) -> Result<(), String> {
    let (decoded_secret, mode) = parse_mtproto_secret_bytes(secret_str)?;
    let cap = derive_web_bridge_capability(&decoded_secret, &cfg.server);
    let session = establish_tproxy_session(addr, cfg, &cap).await?;

    let host_hdr = format_host_header(&cfg.server, cfg.port);
    let wss_url = format!("wss://{}{}/api/v1/ws", host_hdr, session.base_prefix);
    let origin_hdr = format!("https://{}", strip_ip_brackets(&cfg.server));
    let proto_hdr = format!("tproxy-v1.{}", session.session_token);

    let ws_remote = connect_verified_wss(
        addr,
        &host_hdr,
        &wss_url,
        &[("Origin", &origin_hdr), ("Sec-WebSocket-Protocol", &proto_hdr)],
    )
    .await?;

    let (mut rem_write, mut rem_read) = ws_remote.split();
    let (mut loc_write, mut loc_read) = ws_local.split();

    let stream_id: u32 = 1;
    let is_padded = !matches!(mode, MtprotoSecretMode::Plain { .. });
    let tag = if is_padded {
        [0xdd, 0xdd, 0xdd, 0xdd]
    } else {
        [0xef, 0xef, 0xef, 0xef]
    };
    let signed_dc = encode_signed_dc_id(params.dc_id, params.is_test, params.is_media);
    let mut obf = build_obfuscated2_state(Some(mode.secret_bytes()), tag, signed_dc);

    let mut open_batch = encode_tproxy_frame(FRAME_OPEN, stream_id, &[]);
    open_batch.extend_from_slice(&encode_tproxy_frame(FRAME_DATA, stream_id, &obf.init_packet));
    rem_write
        .send(Message::Binary(open_batch))
        .await
        .map_err(|e| e.to_string())?;

    let (up_tx, mut up_rx) = mpsc::channel::<Vec<u8>>(64);
    let (down_tx, mut down_rx) = mpsc::channel::<Vec<u8>>(64);

    let loc_writer = tokio::spawn(async move {
        while let Some(frame) = down_rx.recv().await {
            if loc_write.send(Message::Binary(frame)).await.is_err() {
                break;
            }
        }
        let _ = loc_write.close().await;
    });

    let loc_reader = tokio::spawn(async move {
        let mut pending = Vec::new();
        while let Some(msg) = loc_read.next().await {
            match msg {
                Ok(Message::Binary(b)) => {
                    pending.extend_from_slice(&b);
                    match drain_abridged_payloads(&mut pending) {
                        Ok(payloads) => {
                            for p in payloads {
                                if up_tx.send(p).await.is_err() {
                                    return;
                                }
                            }
                        }
                        Err(_) => break,
                    }
                }
                Ok(Message::Close(_)) | Err(_) => break,
                _ => {}
            }
        }
    });

    let mut mtproto_rx_buf: Vec<u8> = Vec::with_capacity(8192);
    let mut consumed_window: u32 = 0;

    loop {
        tokio::select! {
            maybe_payload = up_rx.recv() => {
                let Some(payload) = maybe_payload else {
                    let _ = rem_write.send(Message::Binary(encode_tproxy_frame(FRAME_CLOSE, stream_id, &[]))).await;
                    break;
                };
                let plain_wire = if is_padded {
                    let pad_len: usize = OsRng.gen_range(0..16);
                    let total = payload.len() + pad_len;
                    let mut v = Vec::with_capacity(4 + total);
                    v.extend_from_slice(&(total as u32).to_le_bytes());
                    v.extend_from_slice(&payload);
                    if pad_len > 0 {
                        let s = v.len();
                        v.resize(s + pad_len, 0);
                        OsRng.fill_bytes(&mut v[s..]);
                    }
                    v
                } else {
                    let Ok(ab) = encode_abridged_frame(&payload) else { break };
                    ab
                };
                let mut enc_wire = plain_wire;
                obf.encryptor.apply_keystream(&mut enc_wire);

                let mut send_err = false;
                for chunk in enc_wire.chunks(65536) {
                    let frame = encode_tproxy_frame(FRAME_DATA, stream_id, chunk);
                    if rem_write.send(Message::Binary(frame)).await.is_err() {
                        send_err = true;
                        break;
                    }
                }
                if send_err {
                    break;
                }
            }
            rem_msg = rem_read.next() => {
                match rem_msg {
                    Some(Ok(Message::Binary(batch))) => {
                        let Ok(frames) = decode_tproxy_frames(&batch) else { break };
                        let mut should_close = false;
                        for (ft, sid, payload) in frames {
                            match ft {
                                FRAME_DATA if sid == stream_id => {
                                    let mut dec_bytes = payload;
                                    consumed_window = consumed_window.saturating_add(dec_bytes.len() as u32);
                                    obf.decryptor.apply_keystream(&mut dec_bytes);
                                    mtproto_rx_buf.extend_from_slice(&dec_bytes);
                                    if mtproto_rx_buf.len() > MAX_MTPROTO_FRAME_BYTES + 64 {
                                        should_close = true;
                                        break;
                                    }
                                    // Parse complete MTProto frames from decrypted stream
                                    loop {
                                        if is_padded {
                                            if mtproto_rx_buf.len() < 4 { break; }
                                            let tlen = u32::from_le_bytes([
                                                mtproto_rx_buf[0], mtproto_rx_buf[1], mtproto_rx_buf[2], mtproto_rx_buf[3]
                                            ]) as usize;
                                            if tlen < 4 || tlen > MAX_MTPROTO_FRAME_BYTES {
                                                should_close = true;
                                                break;
                                            }
                                            if mtproto_rx_buf.len() < 4 + tlen { break; }
                                            let raw_frame: Vec<u8> = mtproto_rx_buf.drain(..4 + tlen).skip(4).collect();
                                            let Ok(clean) = strip_padded_intermediate_padding(&raw_frame) else {
                                                should_close = true;
                                                break;
                                            };
                                            let Ok(ab) = encode_abridged_frame(clean) else {
                                                should_close = true;
                                                break;
                                            };
                                            if down_tx.send(ab).await.is_err() {
                                                should_close = true;
                                                break;
                                            }
                                        } else {
                                            match drain_abridged_payloads(&mut mtproto_rx_buf) {
                                                Ok(list) => {
                                                    if list.is_empty() { break; }
                                                    for item in list {
                                                        if let Ok(ab) = encode_abridged_frame(&item) {
                                                            if down_tx.send(ab).await.is_err() {
                                                                should_close = true;
                                                                break;
                                                            }
                                                        }
                                                    }
                                                }
                                                Err(_) => {
                                                    should_close = true;
                                                    break;
                                                }
                                            }
                                        }
                                    }
                                }
                                FRAME_PING if sid == 0 => {
                                    let pong = encode_tproxy_frame(FRAME_PONG, 0, &payload);
                                    if rem_write.send(Message::Binary(pong)).await.is_err() {
                                        should_close = true;
                                    }
                                }
                                FRAME_WINDOW => {}
                                FRAME_CLOSE if sid == stream_id => { should_close = true; }
                                FRAME_BYE => { should_close = true; }
                                _ => {}
                            }
                        }
                        if should_close {
                            break;
                        }
                        if consumed_window >= INITIAL_WINDOW_BYTES / 4 {
                            let win = encode_tproxy_frame(FRAME_WINDOW, stream_id, &consumed_window.to_be_bytes());
                            consumed_window = 0;
                            if rem_write.send(Message::Binary(win)).await.is_err() {
                                break;
                            }
                        }
                    }
                    Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                    _ => {}
                }
            }
        }
    }

    drop(down_tx);
    let _ = loc_reader.abort();
    let _ = loc_writer.await;
    Ok(())
}

async fn bridge_tg_ws_bypass_session(
    ws_local: tokio_tungstenite::WebSocketStream<TcpStream>,
    cfg: ActiveTgProxy,
    params: BridgeRequestParams,
) -> Result<(), String> {
    let media_suffix = if params.is_media { "-1" } else { "" };
    let host = format!("kws{}{}.web.telegram.org", params.dc_id, media_suffix);
    let path = if params.is_test { "/apiws_test" } else { "/apiws" };
    let wss_url = format!("wss://{}{}", host, path);
    let headers = [
        ("Sec-WebSocket-Protocol", "binary"),
        ("Origin", "https://web.telegram.org"),
    ];

    let edge_ip_str = validate_public_edge_ip(&cfg.server)?;
    let edge_ip: IpAddr = edge_ip_str.parse().map_err(|_| "Invalid Edge IP".to_string())?;
    let edge_addr = SocketAddr::new(edge_ip, 443);

    const BACKUP_EDGE_IPS: &[&str] = &[
        "149.154.167.220",
        "149.154.167.222",
        "149.154.175.50",
        "149.154.167.51",
    ];
    let zws_host = format!("zws{}{}.web.telegram.org", params.dc_id, media_suffix);
    let zws_url = format!("wss://{}{}", zws_host, path);

    let mut targets: Vec<(SocketAddr, String, String)> = Vec::new();
    targets.push((edge_addr, host.clone(), wss_url.clone()));
    targets.push((edge_addr, zws_host, zws_url));
    for backup_ip in BACKUP_EDGE_IPS {
        if *backup_ip == edge_ip_str {
            continue;
        }
        if let Ok(ip) = backup_ip.parse::<IpAddr>() {
            targets.push((SocketAddr::new(ip, 443), host.clone(), wss_url.clone()));
        }
    }

    let mut ws_remote_opt = None;
    let mut last_err = String::new();
    for (addr, sni_host, url) in &targets {
        match connect_verified_wss(*addr, sni_host, url, &headers).await {
            Ok(ws) => {
                ws_remote_opt = Some(ws);
                break;
            }
            Err(err) => {
                last_err = err;
            }
        }
    }

    let ws_remote = match ws_remote_opt {
        Some(ws) => ws,
        None => {
            let forbidden = current_forbidden_ports();
            match resolve_safe_upstream("webproxy", &host, 443, &forbidden).await {
                Ok(dns_addr) => match connect_verified_wss(dns_addr, &host, &wss_url, &headers).await {
                    Ok(ws) => ws,
                    Err(err) => {
                        eprintln!("[ethernet][tg_bridge] ws bypass failed for dc{}: {}", params.dc_id, err);
                        return Err(err);
                    }
                },
                Err(_) => {
                    eprintln!("[ethernet][tg_bridge] ws bypass failed for dc{}: {}", params.dc_id, last_err);
                    return Err(last_err);
                }
            }
        }
    };

    relay_wss_obfuscated2(ws_local, ws_remote, params).await
}

async fn bridge_webproxy_direct_wss(
    ws_local: tokio_tungstenite::WebSocketStream<TcpStream>,
    cfg: &ActiveTgProxy,
    addr: SocketAddr,
    params: BridgeRequestParams,
) -> Result<(), String> {
    let host_hdr = format_host_header(&cfg.server, cfg.port);
    let test_suffix = if params.is_test { "_test" } else { "" };
    let media_suffix = if params.is_media { "-1" } else { "" };
    let resolved_path = match cfg.path.as_deref() {
        Some(p) if !p.is_empty() => p
            .replace("{dc}", &params.dc_id.to_string())
            .replace("{media}", media_suffix)
            .replace("{test}", test_suffix),
        _ => format!("/apiws{}", test_suffix),
    };
    let wss_url = format!("wss://{}{}", host_hdr, resolved_path);

    let ws_remote = connect_verified_wss(
        addr,
        &host_hdr,
        &wss_url,
        &[("Sec-WebSocket-Protocol", "binary")],
    )
    .await?;

    relay_wss_obfuscated2(ws_local, ws_remote, params).await
}

async fn relay_wss_obfuscated2(
    ws_local: tokio_tungstenite::WebSocketStream<TcpStream>,
    ws_remote: tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<TcpStream>>,
    params: BridgeRequestParams,
) -> Result<(), String> {
    let (mut rem_write, mut rem_read) = ws_remote.split();
    let (mut loc_write, mut loc_read) = ws_local.split();

    let signed_dc = encode_signed_dc_id(params.dc_id, params.is_test, params.is_media);
    let mut obf = build_obfuscated2_state(None, [0xef, 0xef, 0xef, 0xef], signed_dc);

    rem_write
        .send(Message::Binary(obf.init_packet.to_vec()))
        .await
        .map_err(|e| e.to_string())?;

    let (up_tx, mut up_rx) = mpsc::channel::<Vec<u8>>(64);
    let (down_tx, mut down_rx) = mpsc::channel::<Vec<u8>>(64);

    let loc_writer = tokio::spawn(async move {
        while let Some(frame) = down_rx.recv().await {
            if loc_write.send(Message::Binary(frame)).await.is_err() {
                break;
            }
        }
        let _ = loc_write.close().await;
    });

    let loc_reader = tokio::spawn(async move {
        let mut pending = Vec::new();
        while let Some(msg) = loc_read.next().await {
            match msg {
                Ok(Message::Binary(b)) => {
                    pending.extend_from_slice(&b);
                    match drain_abridged_payloads(&mut pending) {
                        Ok(payloads) => {
                            for p in payloads {
                                if up_tx.send(p).await.is_err() {
                                    return;
                                }
                            }
                        }
                        Err(_) => break,
                    }
                }
                Ok(Message::Close(_)) | Err(_) => break,
                _ => {}
            }
        }
    });

    let mut rx_plain_buf = Vec::with_capacity(8192);
    loop {
        tokio::select! {
            maybe_payload = up_rx.recv() => {
                let Some(payload) = maybe_payload else { break };
                let Ok(mut ab) = encode_abridged_frame(&payload) else { break };
                obf.encryptor.apply_keystream(&mut ab);
                if rem_write.send(Message::Binary(ab)).await.is_err() {
                    break;
                }
            }
            rem_msg = rem_read.next() => {
                match rem_msg {
                    Some(Ok(Message::Binary(mut bytes))) => {
                        obf.decryptor.apply_keystream(&mut bytes);
                        rx_plain_buf.extend_from_slice(&bytes);
                        if rx_plain_buf.len() > MAX_MTPROTO_FRAME_BYTES + 64 {
                            break;
                        }
                        match drain_abridged_payloads(&mut rx_plain_buf) {
                            Ok(payloads) => {
                                for p in payloads {
                                    if let Ok(ab) = encode_abridged_frame(&p) {
                                        if down_tx.send(ab).await.is_err() {
                                            break;
                                        }
                                    }
                                }
                            }
                            Err(_) => break,
                        }
                    }
                    Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                    _ => {}
                }
            }
        }
    }

    drop(down_tx);
    let _ = loc_reader.abort();
    let _ = loc_writer.await;
    Ok(())
}

// ============================================================================
// Real Protocol-Level Ping Probes
// ============================================================================

pub async fn test_ping_tg_ws_bypass(edge_ip_raw: &str) -> Result<i64, String> {
    let clean_ip = validate_public_edge_ip(edge_ip_raw)?;
    let ip: IpAddr = clean_ip.parse().map_err(|_| "Invalid Edge IP".to_string())?;
    let addr = SocketAddr::new(ip, 443);

    let start = std::time::Instant::now();
    if connect_verified_wss(
        addr,
        "kws2.web.telegram.org",
        "wss://kws2.web.telegram.org/apiws",
        &[
            ("Sec-WebSocket-Protocol", "binary"),
            ("Origin", "https://web.telegram.org"),
        ],
    )
    .await
    .is_ok()
    {
        Ok(start.elapsed().as_millis() as i64)
    } else {
        Ok(-1)
    }
}

pub async fn test_ping_mtproto(server: &str, port: u16, secret: &str) -> Result<i64, String> {
    let (_, mode) = parse_mtproto_secret_bytes(secret)?;
    let forbidden = current_forbidden_ports();
    let addr = resolve_safe_upstream("mtproto", server, port, &forbidden).await?;

    let start = std::time::Instant::now();
    match &mode {
        MtprotoSecretMode::FakeTls { secret, domain } => {
            if FakeTlsStream::connect(addr, secret, domain).await.is_ok() {
                Ok(start.elapsed().as_millis() as i64)
            } else {
                Ok(-1)
            }
        }
        MtprotoSecretMode::Plain { .. } | MtprotoSecretMode::Padded { .. } => {
            let res = tokio::time::timeout(Duration::from_millis(5000), TcpStream::connect(addr)).await;
            if let Ok(Ok(mut tcp)) = res {
                let tag = if matches!(mode, MtprotoSecretMode::Padded { .. }) {
                    [0xdd, 0xdd, 0xdd, 0xdd]
                } else {
                    [0xef, 0xef, 0xef, 0xef]
                };
                let state = build_obfuscated2_state(Some(mode.secret_bytes()), tag, 2);
                if tcp.write_all(&state.init_packet).await.is_ok() {
                    return Ok(start.elapsed().as_millis() as i64);
                }
            }
            Ok(-1)
        }
    }
}

pub async fn test_ping_webproxy(
    server: &str,
    port: u16,
    secret: Option<&str>,
    path: Option<&str>,
) -> Result<i64, String> {
    let forbidden = current_forbidden_ports();
    let addr = resolve_safe_upstream("webproxy", server, port, &forbidden).await?;
    let clean_path = match path {
        Some(p) => Some(validate_webproxy_path(p)?).filter(|s| !s.is_empty()),
        None => None,
    };
    let clean_sec = match secret.map(str::trim).filter(|s| !s.is_empty()) {
        Some(s) => Some(parse_mtproto_secret_bytes(s)?.0),
        None => None,
    };

    let start = std::time::Instant::now();
    let cfg = ActiveTgProxy {
        protocol: "webproxy".to_string(),
        server: server.trim().to_string(),
        port,
        secret: secret.map(|s| s.trim().to_string()),
        path: clean_path,
    };

    if let Some(sec_bytes) = clean_sec {
        let cap = derive_web_bridge_capability(&sec_bytes, server);
        if establish_tproxy_session(addr, &cfg, &cap).await.is_ok() {
            return Ok(start.elapsed().as_millis() as i64);
        }
        return Ok(-1);
    }

    let host_hdr = format_host_header(&cfg.server, cfg.port);
    let test_path = cfg.path.as_deref().unwrap_or("/apiws").replace("{dc}", "2").replace("{media}", "").replace("{test}", "");
    let wss_url = format!("wss://{}{}", host_hdr, test_path);
    if connect_verified_wss(addr, &host_hdr, &wss_url, &[("Sec-WebSocket-Protocol", "binary")])
        .await
        .is_ok()
    {
        Ok(start.elapsed().as_millis() as i64)
    } else {
        Ok(-1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mtproto_secret_parsing_supports_plain_dd_ee_and_base64url() {
        let plain = "00112233445566778899aabbccddeeff";
        let (_, m1) = parse_mtproto_secret_bytes(plain).unwrap();
        assert_eq!(m1.kind_name(), "plain");

        let dd = format!("dd{}", plain);
        let (_, m2) = parse_mtproto_secret_bytes(&dd).unwrap();
        assert_eq!(m2.kind_name(), "dd");

        let domain_hex = hex::encode("google.com");
        let ee = format!("ee{}{}", plain, domain_hex);
        let (raw_ee, m3) = parse_mtproto_secret_bytes(&ee).unwrap();
        assert_eq!(
            m3,
            MtprotoSecretMode::FakeTls {
                secret: [
                    0x00, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xaa, 0xbb, 0xcc,
                    0xdd, 0xee, 0xff
                ],
                domain: "google.com".to_string()
            }
        );

        let b64 = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(&raw_ee);
        let (_, m4) = parse_mtproto_secret_bytes(&b64).unwrap();
        assert_eq!(m3, m4);

        assert!(parse_mtproto_secret_bytes("1234").is_err());
        assert!(parse_mtproto_secret_bytes("ff00112233445566778899aabbccddeeff").is_err());
        let bad_domain = format!("ee{}{}", plain, hex::encode("bad domain/path"));
        assert!(parse_mtproto_secret_bytes(&bad_domain).is_err());
    }

    #[test]
    fn obfuscated2_state_patches_dc_and_produces_reversible_stream() {
        let secret = [0x42u8; 16];
        let mut s_client = build_obfuscated2_state(Some(&secret), [0xdd, 0xdd, 0xdd, 0xdd], -10002);
        assert_eq!(encode_signed_dc_id(2, true, true), -10002);
        assert_ne!(s_client.init_packet[0], 0xef);
        assert_ne!(s_client.init_packet[4..8], [0, 0, 0, 0]);

        // Reconstruct server-side decryptor from init_packet + secret
        let mut h_enc = Sha256::new();
        h_enc.update(&s_client.init_packet[8..40]);
        h_enc.update(secret);
        let ek: [u8; 32] = h_enc.finalize().into();
        let mut eiv = [0u8; 16];
        eiv.copy_from_slice(&s_client.init_packet[40..56]);
        let mut server_dec = Aes256Ctr::new((&ek).into(), (&eiv).into());
        let mut header_copy = s_client.init_packet;
        server_dec.apply_keystream(&mut header_copy);
        assert_eq!(&header_copy[56..60], &[0xdd, 0xdd, 0xdd, 0xdd]);
        assert_eq!(i16::from_le_bytes([header_copy[60], header_copy[61]]), -10002);

        let mut msg = b"hello mtproto".to_vec();
        s_client.encryptor.apply_keystream(&mut msg);
        server_dec.apply_keystream(&mut msg);
        assert_eq!(&msg, b"hello mtproto");
    }

    #[test]
    fn faketls_client_hello_is_517_bytes_and_valid_hmac() {
        let secret = [0x99u8; 16];
        let ts = 1_700_000_000u32;
        let (pkt, random) = build_faketls_client_hello(&secret, "cloudflare.com", ts);
        assert_eq!(pkt.len(), 517);
        assert_eq!(&pkt[0..5], &[0x16, 0x03, 0x01, 0x02, 0x00]);
        assert_eq!(&pkt[11..43], &random);

        let mut zeroed = pkt.clone();
        zeroed[11..43].fill(0);
        let mut mac = <HmacSha256 as Mac>::new_from_slice(&secret).unwrap();
        mac.update(&zeroed);
        let mut expected: [u8; 32] = mac.finalize().into_bytes().into();
        let ts_le = ts.to_le_bytes();
        for i in 0..4 {
            expected[28 + i] ^= ts_le[i];
        }
        assert_eq!(random, expected);
    }

    #[test]
    fn padded_intermediate_strips_random_padding_accurately() {
        // 4-byte error + 7 bytes pad
        let err_frame = [0xfau8, 0xfe, 0xff, 0xff, 1, 2, 3, 4, 5, 6, 7];
        assert_eq!(strip_padded_intermediate_padding(&err_frame).unwrap(), &err_frame[..4]);

        // Unencrypted DH message (auth_key_id=0, msg_id=8B, len=12, body=12B, pad=5B)
        let mut unenc = vec![0u8; 20 + 12 + 5];
        unenc[16..20].copy_from_slice(&12u32.to_le_bytes());
        unenc[20..32].fill(0xaa);
        assert_eq!(strip_padded_intermediate_padding(&unenc).unwrap().len(), 32);

        // Encrypted MTProto 2.0 (24B header + 32B ciphertext + 9B pad = 65B)
        let enc = vec![0x55u8; 24 + 32 + 9];
        assert_eq!(strip_padded_intermediate_padding(&enc).unwrap().len(), 56);
    }

    #[test]
    fn webproxy_capability_and_frames_roundtrip() {
        let cap = derive_web_bridge_capability(b"0123456789abcdef", "Example.COM");
        assert_eq!(cap.len(), 43);

        let mut batch = encode_tproxy_frame(FRAME_HELLO, 0, &[0x01]);
        batch.extend_from_slice(&encode_tproxy_frame(FRAME_DATA, 42, b"payload"));
        let decoded = decode_tproxy_frames(&batch).unwrap();
        assert_eq!(decoded.len(), 2);
        assert_eq!(decoded[0], (FRAME_HELLO, 0, vec![0x01]));
        assert_eq!(decoded[1], (FRAME_DATA, 42, b"payload".to_vec()));
    }

    #[tokio::test]
    async fn ssrf_blocks_private_and_loopback_for_webproxy_and_allows_explicit_mtproto_loopback() {
        assert!(resolve_safe_upstream("webproxy", "127.0.0.1", 443, &[50000]).await.is_err());
        assert!(resolve_safe_upstream("webproxy", "localhost", 443, &[50000]).await.is_err());
        assert!(resolve_safe_upstream("mtproto", "10.0.0.1", 443, &[50000]).await.is_err());
        assert!(resolve_safe_upstream("mtproto", "192.168.1.5", 443, &[50000]).await.is_err());
        assert!(resolve_safe_upstream("mtproto", "169.254.169.254", 80, &[50000]).await.is_err());
        assert!(resolve_safe_upstream("mtproto", "0.0.0.0", 443, &[50000]).await.is_err());
        assert!(resolve_safe_upstream("mtproto", "127.0.0.1", 50000, &[50000]).await.is_err());

        // External local tg-ws-proxy on 127.0.0.1:1443 is permitted only for mtproto
        let ok = resolve_safe_upstream("mtproto", "127.0.0.1", 1443, &[50000]).await.unwrap();
        assert_eq!(ok.port(), 1443);
    }

    #[test]
    fn constant_time_eq_works() {
        assert!(constant_time_eq(b"secret-token", b"secret-token"));
        assert!(!constant_time_eq(b"secret-token", b"secret-tokem"));
        assert!(!constant_time_eq(b"secret", b"secret-token"));
    }

    #[test]
    fn public_edge_ip_validator_accepts_public_and_blocks_private() {
        assert_eq!(validate_public_edge_ip("149.154.167.220").unwrap(), "149.154.167.220");
        assert!(validate_public_edge_ip("127.0.0.1").is_err());
        assert!(validate_public_edge_ip("10.0.0.1").is_err());
        assert!(validate_public_edge_ip("192.168.1.1").is_err());
        assert!(validate_public_edge_ip("169.254.169.254").is_err());
        assert!(validate_public_edge_ip("0.0.0.0").is_err());
        assert!(validate_public_edge_ip("example.com").is_err());
    }
}
