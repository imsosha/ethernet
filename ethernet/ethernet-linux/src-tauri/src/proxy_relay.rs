use std::pin::Pin;
use std::sync::{Arc, OnceLock, RwLock};
use std::task::{Context, Poll};
use std::time::Duration;

use base64::Engine;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf};
use tokio::net::{TcpListener, TcpStream};

enum UpstreamStream {
    Plain(TcpStream),
    Tls(tokio_native_tls::TlsStream<TcpStream>),
}

impl UpstreamStream {
    fn set_nodelay(&self, nodelay: bool) -> std::io::Result<()> {
        match self {
            UpstreamStream::Plain(s) => s.set_nodelay(nodelay),
            UpstreamStream::Tls(s) => s.get_ref().get_ref().get_ref().set_nodelay(nodelay),
        }
    }
}

impl AsyncRead for UpstreamStream {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        match self.get_mut() {
            UpstreamStream::Plain(s) => Pin::new(s).poll_read(cx, buf),
            UpstreamStream::Tls(s) => Pin::new(s).poll_read(cx, buf),
        }
    }
}

impl AsyncWrite for UpstreamStream {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        match self.get_mut() {
            UpstreamStream::Plain(s) => Pin::new(s).poll_write(cx, buf),
            UpstreamStream::Tls(s) => Pin::new(s).poll_write(cx, buf),
        }
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        match self.get_mut() {
            UpstreamStream::Plain(s) => Pin::new(s).poll_flush(cx),
            UpstreamStream::Tls(s) => Pin::new(s).poll_flush(cx),
        }
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        match self.get_mut() {
            UpstreamStream::Plain(s) => Pin::new(s).poll_shutdown(cx),
            UpstreamStream::Tls(s) => Pin::new(s).poll_shutdown(cx),
        }
    }
}

use crate::{security, settings};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpstreamProxy {
    pub protocol: String,
    pub server: String,
    pub port: u16,
    pub username: Option<String>,
    pub password: Option<String>,
}

static RELAY_PORT: OnceLock<u16> = OnceLock::new();
static ACTIVE_UPSTREAM: OnceLock<Arc<RwLock<Option<UpstreamProxy>>>> = OnceLock::new();
static ACTIVE_TG_WS_EDGE: OnceLock<Arc<RwLock<Option<std::net::IpAddr>>>> = OnceLock::new();

fn upstream_store() -> &'static Arc<RwLock<Option<UpstreamProxy>>> {
    ACTIVE_UPSTREAM.get_or_init(|| Arc::new(RwLock::new(None)))
}

fn tg_ws_edge_store() -> &'static Arc<RwLock<Option<std::net::IpAddr>>> {
    ACTIVE_TG_WS_EDGE.get_or_init(|| Arc::new(RwLock::new(None)))
}

fn is_telegram_ws_host(host: &str) -> bool {
    let lower = host.trim().to_ascii_lowercase();
    let Some(prefix) = lower.strip_suffix(".web.telegram.org") else {
        return false;
    };
    if matches!(prefix, "pluto" | "venus" | "aurora" | "vesta" | "flora") {
        return true;
    }
    let clean = prefix.strip_suffix("-1").unwrap_or(prefix);
    if let Some(dc_str) = clean.strip_prefix("zws").or_else(|| clean.strip_prefix("kws")) {
        return matches!(dc_str, "1" | "2" | "3" | "4" | "5");
    }
    false
}

fn read_tg_ws_edge_from_settings() -> Option<std::net::IpAddr> {
    let s = settings::read_settings();
    let ps = s.get("proxySettings").and_then(|v| v.as_object());
    let bypass_obj = ps
        .and_then(|p| p.get("tgWsBypass"))
        .and_then(|v| v.as_object());
    let enabled = bypass_obj
        .and_then(|b| b.get("enabled"))
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    if !enabled {
        return None;
    }
    let ip_str = bypass_obj
        .and_then(|b| b.get("edgeIp"))
        .and_then(|v| v.as_str())
        .and_then(|raw| crate::tg_proxy_bridge::validate_public_edge_ip(raw).ok())
        .unwrap_or_else(|| crate::tg_proxy_bridge::DEFAULT_TG_WS_EDGE_IP.to_string());
    ip_str.parse::<std::net::IpAddr>().ok()
}

fn read_active_proxy_from_settings() -> Option<UpstreamProxy> {
    let s = settings::read_settings();
    let ps = s.get("proxySettings")?.as_object()?;
    let enabled = ps.get("enabled").and_then(|v| v.as_bool()).unwrap_or(false);
    let active_id = ps.get("activeProxyId").and_then(|v| v.as_str()).unwrap_or("");
    if !enabled || active_id.is_empty() {
        return None;
    }
    let proxies = ps.get("proxies")?.as_array()?;
    let proxy = proxies
        .iter()
        .find(|p| p.get("id").and_then(|v| v.as_str()) == Some(active_id))?;

    let protocol = proxy
        .get("protocol")
        .and_then(|v| v.as_str())
        .unwrap_or("socks5")
        .trim()
        .to_ascii_lowercase();
    let server = proxy.get("server").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let port = proxy.get("port").and_then(|v| v.as_u64()).unwrap_or(0);

    if !matches!(protocol.as_str(), "socks5" | "socks4" | "http" | "https")
        || !security::is_valid_proxy_host(&server)
        || !(1..=65535).contains(&port)
    {
        return None;
    }

    let auth = proxy.get("auth");
    let username = auth
        .and_then(|a| a.get("username"))
        .and_then(|v| v.as_str())
        .map(str::to_string)
        .filter(|s| !s.is_empty());
    let password = auth
        .and_then(|a| a.get("password"))
        .and_then(|v| v.as_str())
        .map(str::to_string)
        .filter(|s| !s.is_empty());

    Some(UpstreamProxy {
        protocol,
        server,
        port: port as u16,
        username,
        password,
    })
}

pub fn reload_from_settings() {
    let next = read_active_proxy_from_settings();
    let next_edge = if next.is_none() {
        read_tg_ws_edge_from_settings()
    } else {
        None
    };
    if let Ok(mut guard) = upstream_store().write() {
        *guard = next;
    }
    if let Ok(mut guard) = tg_ws_edge_store().write() {
        *guard = next_edge;
    }
}

#[cfg(target_os = "windows")]
pub(crate) fn is_peer_in_own_process_tree(peer_port: u16, relay_port: u16) -> bool {
    use std::ptr::null_mut;

    #[repr(C)]
    struct MibTcpRowOwnerPid {
        dw_state: u32,
        dw_local_addr: u32,
        dw_local_port: u32,
        dw_remote_addr: u32,
        dw_remote_port: u32,
        dw_owning_pid: u32,
    }

    #[link(name = "iphlpapi")]
    extern "system" {
        fn GetExtendedTcpTable(
            p_tcp_table: *mut core::ffi::c_void,
            pdw_size: *mut u32,
            b_order: i32,
            ul_af: u32,
            table_class: u32,
            reserved: u32,
        ) -> u32;
    }

    const AF_INET: u32 = 2;
    const TCP_TABLE_OWNER_PID_CONNECTIONS: u32 = 4;
    const ERROR_INSUFFICIENT_BUFFER: u32 = 122;

    let mut size: u32 = 0;
    let first = unsafe {
        GetExtendedTcpTable(null_mut(), &mut size, 0, AF_INET, TCP_TABLE_OWNER_PID_CONNECTIONS, 0)
    };
    if first != ERROR_INSUFFICIENT_BUFFER && first != 0 {
        return false;
    }
    if size < 4 {
        return false;
    }

    let mut buf = vec![0u8; size as usize + 64];
    let mut cap = buf.len() as u32;
    let status = unsafe {
        GetExtendedTcpTable(
            buf.as_mut_ptr() as *mut core::ffi::c_void,
            &mut cap,
            0,
            AF_INET,
            TCP_TABLE_OWNER_PID_CONNECTIONS,
            0,
        )
    };
    if status != 0 || (cap as usize) < 4 {
        return false;
    }

    let num_entries = u32::from_ne_bytes([buf[0], buf[1], buf[2], buf[3]]) as usize;
    let row_size = std::mem::size_of::<MibTcpRowOwnerPid>();
    let available_rows = (buf.len().saturating_sub(4)) / row_size;
    let count = num_entries.min(available_rows);

    let loopback_ne = u32::from_ne_bytes([127, 0, 0, 1]);
    let own_pids = crate::win_mem::get_own_process_tree_pids();

    for i in 0..count {
        let offset = 4 + i * row_size;
        let row_ptr = unsafe { buf.as_ptr().add(offset) as *const MibTcpRowOwnerPid };
        let row = unsafe { std::ptr::read_unaligned(row_ptr) };
        let local_port = u16::from_be((row.dw_local_port & 0xFFFF) as u16);
        let remote_port = u16::from_be((row.dw_remote_port & 0xFFFF) as u16);
        if row.dw_local_addr == loopback_ne
            && row.dw_remote_addr == loopback_ne
            && local_port == peer_port
            && remote_port == relay_port
        {
            return own_pids.contains(&row.dw_owning_pid);
        }
    }

    false
}

#[cfg(target_os = "linux")]
pub(crate) fn is_peer_in_own_process_tree(peer_port: u16, relay_port: u16) -> bool {
    let Ok(status) = std::fs::read_to_string("/proc/self/status") else {
        return false;
    };
    let my_uid = status
        .lines()
        .find_map(|line| {
            line.strip_prefix("Uid:")
                .and_then(|rest| rest.split_whitespace().next())
                .and_then(|s| s.parse::<u32>().ok())
        });
    let Some(my_uid) = my_uid else {
        return false;
    };

    let find_inode_in_proc_net = |path: &str| -> Option<(u32, String)> {
        let content = std::fs::read_to_string(path).ok()?;
        for line in content.lines().skip(1) {
            let cols: Vec<&str> = line.split_whitespace().collect();
            if cols.len() < 10 {
                continue;
            }
            let Some((_, lport_hex)) = cols[1].split_once(':') else {
                continue;
            };
            let Some((_, rport_hex)) = cols[2].split_once(':') else {
                continue;
            };
            let Ok(lport) = u16::from_str_radix(lport_hex, 16) else {
                continue;
            };
            let Ok(rport) = u16::from_str_radix(rport_hex, 16) else {
                continue;
            };
            if lport == peer_port && rport == relay_port {
                let uid = cols[7].parse::<u32>().ok()?;
                let inode = cols[9].to_string();
                return Some((uid, inode));
            }
        }
        None
    };

    let Some((sock_uid, inode)) = find_inode_in_proc_net("/proc/net/tcp")
        .or_else(|| find_inode_in_proc_net("/proc/net/tcp6"))
    else {
        return false;
    };
    if sock_uid != my_uid || inode == "0" {
        return false;
    }

    let needle = format!("socket:[{}]", inode);
    let my_pid = std::process::id();
    let mut allowed_pids = std::collections::HashSet::new();
    allowed_pids.insert(my_pid);

    if let Ok(entries) = std::fs::read_dir("/proc") {
        let mut children_map: std::collections::HashMap<u32, Vec<u32>> = std::collections::HashMap::new();
        for entry in entries.flatten() {
            let Ok(pid) = entry.file_name().to_string_lossy().parse::<u32>() else {
                continue;
            };
            if let Ok(stat) = std::fs::read_to_string(entry.path().join("stat")) {
                if let Some(rparen) = stat.rfind(')') {
                    let after = stat[rparen + 1..].trim_start();
                    let mut parts = after.split_whitespace();
                    let _state = parts.next();
                    if let Some(ppid) = parts.next().and_then(|s| s.parse::<u32>().ok()) {
                        children_map.entry(ppid).or_default().push(pid);
                    }
                }
            }
        }
        let mut stack = vec![my_pid];
        while let Some(curr) = stack.pop() {
            if let Some(kids) = children_map.get(&curr) {
                for &kid in kids {
                    if allowed_pids.insert(kid) {
                        stack.push(kid);
                    }
                }
            }
        }
    }

    let pid_owns_socket = |pid: u32| -> bool {
        let fd_dir = format!("/proc/{}/fd", pid);
        if let Ok(fds) = std::fs::read_dir(fd_dir) {
            for fd in fds.flatten() {
                if let Ok(target) = std::fs::read_link(fd.path()) {
                    if target.to_string_lossy() == needle {
                        return true;
                    }
                }
            }
        }
        false
    };

    for pid in &allowed_pids {
        if pid_owns_socket(*pid) {
            return true;
        }
    }

    // Fallback: WebKitGTK WebKitNetworkProcess/WebKitWebProcess can be reparented under systemd/bwrap;
    // verify canonical executable path instead of spoofable /proc/<pid>/comm.
    let own_exe = std::env::current_exe()
        .ok()
        .and_then(|p| std::fs::canonicalize(p).ok());
    let own_dir = own_exe.as_ref().and_then(|me| me.parent());

    if let Ok(entries) = std::fs::read_dir("/proc") {
        for entry in entries.flatten() {
            let Ok(pid) = entry.file_name().to_string_lossy().parse::<u32>() else {
                continue;
            };
            if allowed_pids.contains(&pid) {
                continue;
            }
            let Ok(st) = std::fs::read_to_string(entry.path().join("status")) else {
                continue;
            };
            let proc_uid = st.lines().find_map(|line| {
                line.strip_prefix("Uid:")
                    .and_then(|rest| rest.split_whitespace().next())
                    .and_then(|s| s.parse::<u32>().ok())
            });
            if proc_uid != Some(my_uid) {
                continue;
            }
            let Ok(raw_exe) = std::fs::read_link(entry.path().join("exe")) else {
                continue;
            };
            let exe_path = std::fs::canonicalize(&raw_exe).unwrap_or(raw_exe);
            let is_own = own_exe.as_ref().is_some_and(|me| exe_path == *me);
            let is_webkit = exe_path
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|name| name == "WebKitNetworkProcess" || name == "WebKitWebProcess")
                && (exe_path.starts_with("/usr/lib")
                    || exe_path.starts_with("/usr/libexec")
                    || exe_path.starts_with("/lib")
                    || own_dir.is_some_and(|dir| exe_path.starts_with(dir)));
            if is_own || is_webkit {
                if pid_owns_socket(pid) {
                    return true;
                }
            }
        }
    }

    eprintln!(
        "[ethernet][relay] rejected peer_port={} relay_port={}",
        peer_port, relay_port
    );
    false
}

#[cfg(all(not(target_os = "windows"), not(target_os = "linux")))]
pub(crate) fn is_peer_in_own_process_tree(_peer_port: u16, _relay_port: u16) -> bool {
    false
}

pub(crate) fn active_relay_port() -> Option<u16> {
    RELAY_PORT.get().copied()
}

fn is_valid_tunnel_target_host(host: &str) -> bool {
    let t = host.trim();
    !t.is_empty()
        && !t.starts_with('-')
        && t.len() <= 253
        && !t.chars().any(|c| c.is_control() || c.is_whitespace())
        && t.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':'))
}

fn is_forbidden_tunnel_ip(ip: std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(v4) => {
            v4.is_loopback() || v4.is_unspecified() || v4.is_link_local()
        }
        std::net::IpAddr::V6(v6) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return mapped.is_loopback() || mapped.is_unspecified() || mapped.is_link_local();
            }
            let seg0 = v6.segments()[0];
            let is_link_local_v6 = (seg0 & 0xffc0) == 0xfe80;
            v6.is_loopback() || v6.is_unspecified() || is_link_local_v6
        }
    }
}

fn is_forbidden_tunnel_host(host: &str) -> bool {
    let lower = host.trim().to_ascii_lowercase();
    if lower == "localhost" || lower.ends_with(".localhost") || lower == "ip6-localhost" {
        return true;
    }
    if let Ok(ip) = lower.parse::<std::net::IpAddr>() {
        return is_forbidden_tunnel_ip(ip);
    }
    false
}

pub fn ensure_started() -> Option<u16> {
    if let Some(&port) = RELAY_PORT.get() {
        return Some(port);
    }

    reload_from_settings();

    let std_listener = std::net::TcpListener::bind("127.0.0.1:0").ok()?;
    let port = std_listener.local_addr().ok()?.port();
    std_listener.set_nonblocking(true).ok()?;

    let _ = RELAY_PORT.set(port);

    std::thread::Builder::new()
        .name("eth-proxy-relay".to_string())
        .spawn(move || {
            let Ok(rt) = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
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
                        let _ = handle_client(stream, peer.port(), port, false).await;
                    });
                }
            });
        })
        .ok()?;

    Some(port)
}

fn parse_host_port(authority: &str, default_port: u16) -> Option<(String, u16)> {
    let trimmed = authority.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.starts_with('[') {
        let end = trimmed.find(']')?;
        let host = trimmed[1..end].to_string();
        let rest = trimmed[end + 1..].trim_start_matches(':');
        let port = if rest.is_empty() {
            default_port
        } else {
            rest.parse::<u16>().ok()?
        };
        return Some((host, port));
    }
    if let Some((host, p_str)) = trimmed.rsplit_once(':') {
        if let Ok(p) = p_str.parse::<u16>() {
            return Some((host.to_string(), p));
        }
    }
    Some((trimmed.to_string(), default_port))
}

fn parse_http_proxy_request_target(request_line: &str) -> Option<(bool, String, u16, Option<String>)> {
    if request_line.contains(['\r', '\n', '\0']) {
        return None;
    }
    let mut parts = request_line.split_whitespace();
    let method = parts.next()?;
    let target = parts.next()?;
    let version = parts.next().unwrap_or("HTTP/1.1");
    if !version.starts_with("HTTP/") || parts.next().is_some() {
        return None;
    }

    if method.eq_ignore_ascii_case("CONNECT") {
        let (host, port) = parse_host_port(target, 443)?;
        if !is_valid_tunnel_target_host(&host) || port == 0 {
            return None;
        }
        return Some((true, host, port, None));
    }

    if let Some(after_scheme) = target.strip_prefix("http://") {
        let (authority, path) = match after_scheme.find('/') {
            Some(idx) => (&after_scheme[..idx], &after_scheme[idx..]),
            None => (after_scheme, "/"),
        };
        let (host, port) = parse_host_port(authority, 80)?;
        if !is_valid_tunnel_target_host(&host) || port == 0 {
            return None;
        }
        let rewritten_line = format!("{} {} {}", method, path, version);
        return Some((false, host, port, Some(rewritten_line)));
    }

    None
}

async fn connect_via_socks5(
    proxy: &UpstreamProxy,
    target_host: &str,
    target_port: u16,
) -> Result<TcpStream, String> {
    let mut stream = tokio::time::timeout(
        Duration::from_secs(12),
        TcpStream::connect((proxy.server.as_str(), proxy.port)),
    )
    .await
    .map_err(|_| "SOCKS5 connect timeout".to_string())?
    .map_err(|e| e.to_string())?;

    let _ = stream.set_nodelay(true);

    let has_auth = proxy.username.is_some() || proxy.password.is_some();
    if has_auth {
        stream.write_all(&[0x05, 0x02, 0x00, 0x02]).await.map_err(|e| e.to_string())?;
    } else {
        stream.write_all(&[0x05, 0x01, 0x00]).await.map_err(|e| e.to_string())?;
    }

    let mut method_resp = [0u8; 2];
    stream.read_exact(&mut method_resp).await.map_err(|e| e.to_string())?;
    if method_resp[0] != 0x05 {
        return Err("Invalid SOCKS5 greeting".to_string());
    }

    if method_resp[1] == 0x02 {
        let user = proxy.username.as_deref().unwrap_or("").as_bytes();
        let pass = proxy.password.as_deref().unwrap_or("").as_bytes();
        if user.len() > 255 || pass.len() > 255 {
            return Err("SOCKS5 credentials too long".to_string());
        }
        let mut auth_buf = Vec::with_capacity(3 + user.len() + pass.len());
        auth_buf.push(0x01);
        auth_buf.push(user.len() as u8);
        auth_buf.extend_from_slice(user);
        auth_buf.push(pass.len() as u8);
        auth_buf.extend_from_slice(pass);
        stream.write_all(&auth_buf).await.map_err(|e| e.to_string())?;

        let mut auth_resp = [0u8; 2];
        stream.read_exact(&mut auth_resp).await.map_err(|e| e.to_string())?;
        if auth_resp[1] != 0x00 {
            return Err("SOCKS5 authentication failed".to_string());
        }
    } else if method_resp[1] != 0x00 {
        return Err("SOCKS5 rejected auth methods".to_string());
    }

    let host_bytes = target_host.as_bytes();
    if host_bytes.len() > 255 {
        return Err("Target domain too long".to_string());
    }
    let mut req = Vec::with_capacity(7 + host_bytes.len());
    req.extend_from_slice(&[0x05, 0x01, 0x00, 0x03, host_bytes.len() as u8]);
    req.extend_from_slice(host_bytes);
    req.extend_from_slice(&target_port.to_be_bytes());
    stream.write_all(&req).await.map_err(|e| e.to_string())?;

    let mut head = [0u8; 4];
    stream.read_exact(&mut head).await.map_err(|e| e.to_string())?;
    if head[1] != 0x00 {
        return Err(format!("SOCKS5 connect error code {}", head[1]));
    }
    match head[3] {
        0x01 => {
            let mut skip = [0u8; 6];
            stream.read_exact(&mut skip).await.map_err(|e| e.to_string())?;
        }
        0x03 => {
            let mut len_b = [0u8; 1];
            stream.read_exact(&mut len_b).await.map_err(|e| e.to_string())?;
            let mut skip = vec![0u8; len_b[0] as usize + 2];
            stream.read_exact(&mut skip).await.map_err(|e| e.to_string())?;
        }
        0x04 => {
            let mut skip = [0u8; 18];
            stream.read_exact(&mut skip).await.map_err(|e| e.to_string())?;
        }
        _ => return Err("Unknown SOCKS5 ATYP".to_string()),
    }

    Ok(stream)
}

async fn connect_via_socks4(
    proxy: &UpstreamProxy,
    target_host: &str,
    target_port: u16,
) -> Result<TcpStream, String> {
    let mut stream = tokio::time::timeout(
        Duration::from_secs(12),
        TcpStream::connect((proxy.server.as_str(), proxy.port)),
    )
    .await
    .map_err(|_| "SOCKS4 connect timeout".to_string())?
    .map_err(|e| e.to_string())?;

    let mut req = Vec::with_capacity(12 + target_host.len());
    req.extend_from_slice(&[0x04, 0x01]);
    req.extend_from_slice(&target_port.to_be_bytes());
    req.extend_from_slice(&[0x00, 0x00, 0x00, 0x01]); // SOCKS4a sentinel IP
    req.push(0x00);
    req.extend_from_slice(target_host.as_bytes());
    req.push(0x00);
    stream.write_all(&req).await.map_err(|e| e.to_string())?;

    let mut resp = [0u8; 8];
    stream.read_exact(&mut resp).await.map_err(|e| e.to_string())?;
    if resp[1] != 0x5a {
        return Err(format!("SOCKS4 rejected request ({})", resp[1]));
    }
    Ok(stream)
}

async fn connect_via_http_proxy(
    proxy: &UpstreamProxy,
    target_host: &str,
    target_port: u16,
) -> Result<UpstreamStream, String> {
    let tcp = tokio::time::timeout(
        Duration::from_secs(12),
        TcpStream::connect((proxy.server.as_str(), proxy.port)),
    )
    .await
    .map_err(|_| "HTTP proxy connect timeout".to_string())?
    .map_err(|e| e.to_string())?;

    let _ = tcp.set_nodelay(true);

    let mut stream = if proxy.protocol == "https" {
        let native_conn = native_tls::TlsConnector::new()
            .map_err(|e| format!("HTTPS proxy TLS init error: {e}"))?;
        let connector = tokio_native_tls::TlsConnector::from(native_conn);
        let tls = tokio::time::timeout(
            Duration::from_secs(12),
            connector.connect(proxy.server.as_str(), tcp),
        )
        .await
        .map_err(|_| "HTTPS proxy TLS handshake timeout".to_string())?
        .map_err(|e| format!("HTTPS proxy TLS handshake failed: {e}"))?;
        UpstreamStream::Tls(tls)
    } else {
        UpstreamStream::Plain(tcp)
    };

    let mut req = format!(
        "CONNECT {}:{} HTTP/1.1\r\nHost: {}:{}\r\nProxy-Connection: Keep-Alive\r\n",
        target_host, target_port, target_host, target_port
    );
    if proxy.username.is_some() || proxy.password.is_some() {
        let raw = format!(
            "{}:{}",
            proxy.username.as_deref().unwrap_or(""),
            proxy.password.as_deref().unwrap_or("")
        );
        let encoded = base64::engine::general_purpose::STANDARD.encode(raw);
        req.push_str(&format!("Proxy-Authorization: Basic {}\r\n", encoded));
    }
    req.push_str("\r\n");
    stream.write_all(req.as_bytes()).await.map_err(|e| e.to_string())?;

    let mut buf = Vec::with_capacity(1024);
    let mut byte = [0u8; 1];
    while buf.len() < 16384 {
        let n = stream.read(&mut byte).await.map_err(|e| e.to_string())?;
        if n == 0 {
            return Err("HTTP proxy closed during CONNECT".to_string());
        }
        buf.push(byte[0]);
        if buf.ends_with(b"\r\n\r\n") {
            break;
        }
    }
    let header_str = String::from_utf8_lossy(&buf);
    let status_line = header_str.lines().next().unwrap_or("");
    let mut sp = status_line.split_whitespace();
    let status_ok = sp.next().map_or(false, |v| v.starts_with("HTTP/1.")) && sp.next() == Some("200");
    if !status_ok {
        return Err(format!("HTTP proxy rejected CONNECT: {}", status_line));
    }
    Ok(stream)
}

async fn open_upstream_tunnel(
    target_host: &str,
    target_port: u16,
    relay_port: u16,
    allow_loopback_for_test: bool,
) -> Result<UpstreamStream, String> {
    if !is_valid_tunnel_target_host(target_host) || target_port == 0 {
        return Err("Invalid tunnel target host or port".to_string());
    }
    if target_port == relay_port
        && (target_host.eq_ignore_ascii_case("127.0.0.1")
            || target_host.eq_ignore_ascii_case("localhost")
            || target_host == "::1")
    {
        return Err("Blocked proxy loop".to_string());
    }
    if !allow_loopback_for_test && is_forbidden_tunnel_host(target_host) {
        return Err("Blocked loopback or link-local tunnel target".to_string());
    }

    let active = upstream_store().read().ok().and_then(|g| g.clone());
    match active {
        None => {
            if !allow_loopback_for_test && target_port == 443 && is_telegram_ws_host(target_host) {
                if let Some(edge_ip) = tg_ws_edge_store().read().ok().and_then(|g| *g) {
                    if let Ok(Ok(stream)) = tokio::time::timeout(
                        Duration::from_secs(5),
                        TcpStream::connect(std::net::SocketAddr::new(edge_ip, 443)),
                    )
                    .await
                    {
                        return Ok(UpstreamStream::Plain(stream));
                    }
                }
            }

            let addrs = tokio::time::timeout(
                Duration::from_secs(6),
                tokio::net::lookup_host((target_host, target_port)),
            )
            .await
            .map_err(|_| "DNS lookup timeout".to_string())?
            .map_err(|e| e.to_string())?;

            let mut safe_addrs: Vec<std::net::SocketAddr> = Vec::new();
            for addr in addrs {
                if !allow_loopback_for_test && is_forbidden_tunnel_ip(addr.ip()) {
                    return Err("Blocked DNS resolution to loopback or link-local address".to_string());
                }
                safe_addrs.push(addr);
            }
            if safe_addrs.is_empty() {
                return Err("No addresses resolved for target".to_string());
            }
            // Try IPv4 endpoints before IPv6 so broken IPv6 routes don't block direct connections
            safe_addrs.sort_by_key(|a| a.is_ipv6());

            let mut last_err = "Direct TCP connect timeout".to_string();
            for target_addr in safe_addrs {
                match tokio::time::timeout(
                    Duration::from_secs(5),
                    TcpStream::connect(target_addr),
                )
                .await
                {
                    Ok(Ok(stream)) => return Ok(UpstreamStream::Plain(stream)),
                    Ok(Err(e)) => last_err = e.to_string(),
                    Err(_) => last_err = "Direct TCP connect timeout".to_string(),
                }
            }
            Err(last_err)
        }
        Some(proxy) => {
            if proxy.port == relay_port
                && (proxy.server.eq_ignore_ascii_case("127.0.0.1") || proxy.server.eq_ignore_ascii_case("localhost"))
            {
                return Err("Blocked recursive upstream proxy loop".to_string());
            }
            match proxy.protocol.as_str() {
                "socks5" => connect_via_socks5(&proxy, target_host, target_port).await.map(UpstreamStream::Plain),
                "socks4" => connect_via_socks4(&proxy, target_host, target_port).await.map(UpstreamStream::Plain),
                "http" | "https" => connect_via_http_proxy(&proxy, target_host, target_port).await,
                other => Err(format!("Unsupported proxy protocol: {}", other)),
            }
        }
    }
}

async fn handle_client(
    mut client: TcpStream,
    peer_port: u16,
    relay_port: u16,
    allow_loopback_for_test: bool,
) -> Result<(), String> {
    if !is_peer_in_own_process_tree(peer_port, relay_port) {
        let _ = client.write_all(b"HTTP/1.1 403 Forbidden\r\n\r\n").await;
        return Err("Rejected unauthorized local process connection".to_string());
    }

    let _ = client.set_nodelay(true);
    let mut buf = Vec::with_capacity(2048);
    let mut byte = [0u8; 1];

    while buf.len() < 32768 {
        let n = tokio::time::timeout(Duration::from_secs(10), client.read(&mut byte))
            .await
            .map_err(|_| "Header read timeout".to_string())?
            .map_err(|e| e.to_string())?;
        if n == 0 {
            return Ok(());
        }
        buf.push(byte[0]);
        if buf.ends_with(b"\r\n\r\n") {
            break;
        }
    }

    let raw_req = String::from_utf8_lossy(&buf);
    let mut lines = raw_req.split("\r\n");
    let request_line = lines.next().unwrap_or("");
    let Some((is_connect, host, port, rewritten_first_line)) = parse_http_proxy_request_target(request_line) else {
        let _ = client.write_all(b"HTTP/1.1 400 Bad Request\r\n\r\n").await;
        return Err("Unsupported proxy request".to_string());
    };

    let mut upstream = match open_upstream_tunnel(&host, port, relay_port, allow_loopback_for_test).await {
        Ok(s) => s,
        Err(e) => {
            let _ = client.write_all(b"HTTP/1.1 502 Bad Gateway\r\n\r\n").await;
            return Err(e);
        }
    };
    let _ = upstream.set_nodelay(true);

    if is_connect {
        client
            .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
            .await
            .map_err(|e| e.to_string())?;
    } else if let Some(first_line) = rewritten_first_line {
        let mut rebuilt = String::with_capacity(raw_req.len());
        rebuilt.push_str(&first_line);
        rebuilt.push_str("\r\n");
        for hdr in lines {
            if hdr.is_empty() {
                break;
            }
            let lower = hdr.to_ascii_lowercase();
            if lower.starts_with("proxy-connection:") || lower.starts_with("proxy-authorization:") {
                continue;
            }
            rebuilt.push_str(hdr);
            rebuilt.push_str("\r\n");
        }
        rebuilt.push_str("\r\n");
        upstream.write_all(rebuilt.as_bytes()).await.map_err(|e| e.to_string())?;
    }

    let _ = tokio::io::copy_bidirectional(&mut client, &mut upstream).await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_connect_and_http_targets() {
        assert_eq!(
            parse_http_proxy_request_target("CONNECT web.telegram.org:443 HTTP/1.1"),
            Some((true, "web.telegram.org".to_string(), 443, None))
        );
        assert_eq!(
            parse_http_proxy_request_target("CONNECT [2001:db8::1]:8443 HTTP/1.1"),
            Some((true, "2001:db8::1".to_string(), 8443, None))
        );
        assert_eq!(
            parse_http_proxy_request_target("GET http://example.com:8080/test?a=1 HTTP/1.1"),
            Some((false, "example.com".to_string(), 8080, Some("GET /test?a=1 HTTP/1.1".to_string())))
        );
        assert!(parse_http_proxy_request_target("CONNECT evil\r\nHost:x HTTP/1.1").is_none());
        assert!(parse_http_proxy_request_target("CONNECT -bad:443 HTTP/1.1").is_none());
    }

    #[tokio::test]
    async fn production_tunnel_blocks_loopback_link_local_and_crlf() {
        assert!(open_upstream_tunnel("127.0.0.1", 8080, 9000, false).await.is_err());
        assert!(open_upstream_tunnel("localhost", 8080, 9000, false).await.is_err());
        assert!(open_upstream_tunnel("::1", 8080, 9000, false).await.is_err());
        assert!(open_upstream_tunnel("169.254.169.254", 80, 9000, false).await.is_err());
        assert!(open_upstream_tunnel("evil\nhost", 443, 9000, false).await.is_err());
    }

    #[tokio::test]
    async fn relay_tunnels_connect_traffic() {
        let echo_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let echo_port = echo_listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            if let Ok((mut s, _)) = echo_listener.accept().await {
                let mut buf = [0u8; 5];
                if s.read_exact(&mut buf).await.is_ok() {
                    let _ = s.write_all(&buf).await;
                }
            }
        });

        let relay_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let relay_port = relay_listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            if let Ok((stream, peer)) = relay_listener.accept().await {
                let _ = handle_client(stream, peer.port(), relay_port, true).await;
            }
        });

        let mut conn = TcpStream::connect(("127.0.0.1", relay_port)).await.unwrap();
        let req = format!("CONNECT 127.0.0.1:{} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\n\r\n", echo_port, echo_port);
        conn.write_all(req.as_bytes()).await.unwrap();

        let mut resp = [0u8; 39];
        conn.read_exact(&mut resp).await.unwrap();
        assert!(std::str::from_utf8(&resp).unwrap().starts_with("HTTP/1.1 200"));

        conn.write_all(b"HELLO").await.unwrap();
        let mut echo = [0u8; 5];
        conn.read_exact(&mut echo).await.unwrap();
        assert_eq!(&echo, b"HELLO");
    }

    #[test]
    fn identifies_telegram_ws_hosts() {
        assert!(is_telegram_ws_host("zws2.web.telegram.org"));
        assert!(is_telegram_ws_host("kws4-1.web.telegram.org"));
        assert!(is_telegram_ws_host("venus.web.telegram.org"));
        assert!(!is_telegram_ws_host("web.telegram.org"));
        assert!(!is_telegram_ws_host("evil.com"));
    }
}
