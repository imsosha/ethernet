use std::fs;
use std::path::{Component, Path, PathBuf};

/// Checks if a relative path has only normal segments (no `..`, root, or drive prefix)
/// and resolves strictly inside `base_dir` (canonicalizing base & existing ancestor).
pub fn resolve_contained_path(base_dir: &Path, raw_rel: &str) -> Option<PathBuf> {
    let trimmed = raw_rel.trim();
    if trimmed.is_empty() || trimmed.contains('\0') {
        return None;
    }
    if trimmed.starts_with('/') || trimmed.starts_with('\\') {
        return None;
    }
    if trimmed.len() >= 2
        && trimmed.as_bytes()[0].is_ascii_alphabetic()
        && trimmed.as_bytes()[1] == b':'
    {
        return None;
    }

    let normalized = trimmed.replace('\\', "/");
    let rel_path = Path::new(&normalized);

    let mut clean_rel = PathBuf::new();
    for comp in rel_path.components() {
        match comp {
            Component::Normal(part) => clean_rel.push(part),
            Component::CurDir => {}
            _ => return None,
        }
    }

    if clean_rel.as_os_str().is_empty() {
        return None;
    }

    let base_canon = fs::canonicalize(base_dir).ok()?;
    let candidate = base_canon.join(&clean_rel);

    if candidate.exists() {
        let cand_canon = fs::canonicalize(&candidate).ok()?;
        if cand_canon.starts_with(&base_canon) {
            return Some(cand_canon);
        }
        return None;
    }

    // For targets that don't exist yet (writes/deletes), canonicalize the deepest existing ancestor
    let mut ancestor = candidate.parent();
    while let Some(dir) = ancestor {
        if dir.exists() {
            let dir_canon = fs::canonicalize(dir).ok()?;
            if dir_canon.starts_with(&base_canon) {
                return Some(candidate);
            }
            return None;
        }
        ancestor = dir.parent();
    }

    None
}

/// Validates and sanitizes a single filename/theme identifier (no separators, traversal, or control chars).
pub fn sanitize_single_name(raw: &str, exts_to_strip: &[&str]) -> Result<String, String> {
    let mut s = raw.trim().to_string();
    if s.is_empty() || s.contains('\0') {
        return Err("Empty name".to_string());
    }
    if s.contains('/') || s.contains('\\') || s.contains("..") || s.contains(':') {
        return Err("Invalid characters in name".to_string());
    }
    if s.chars().any(|c| c.is_control()) {
        return Err("Control characters not allowed in name".to_string());
    }

    let lower = s.to_lowercase();
    for ext in exts_to_strip {
        if lower.ends_with(ext) && s.len() > ext.len() {
            s.truncate(s.len() - ext.len());
            break;
        }
    }

    let s = s.trim();
    if s.is_empty() || s == "." || s == ".." {
        return Err("Invalid name".to_string());
    }
    Ok(s.to_string())
}

/// Strict allowlist for external URLs opened via OS shell (blocks `file://`, UNC paths, `tg:`, `ms-msdt:`, etc.).
pub fn is_safe_external_url(raw_url: &str) -> bool {
    let trimmed = raw_url.trim();
    if trimmed.is_empty() {
        return false;
    }
    if trimmed.starts_with("\\\\") || trimmed.starts_with("//") || trimmed.contains('\\') {
        return false;
    }
    if trimmed
        .chars()
        .any(|c| c.is_whitespace() || c.is_control() || matches!(c, '"' | '\'' | '<' | '>' | '`'))
    {
        return false;
    }

    let Some(colon_idx) = trimmed.find(':') else {
        return false;
    };
    let scheme = &trimmed[..colon_idx];
    let rest = &trimmed[colon_idx + 1..];

    if scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https") {
        if !rest.starts_with("//") {
            return false;
        }
        let authority = &rest[2..];
        let host_part = authority.split(['/', '?', '#']).next().unwrap_or("");
        // Reject userinfo (`user:pass@host`) spoofing altogether
        if host_part.contains('@') {
            return false;
        }
        let host = host_part;
        if host.is_empty() || host.starts_with('-') {
            return false;
        }
        let bare_host = if host.starts_with('[') {
            host.split(']').next().map(|h| format!("{}]", h)).unwrap_or_default()
        } else {
            host.split(':').next().unwrap_or("").to_string()
        };
        let bare_lower = bare_host.to_ascii_lowercase();
        if bare_lower.is_empty()
            || bare_lower == "localhost"
            || bare_lower.ends_with(".localhost")
            || bare_lower == "app.localhost"
            || bare_lower.ends_with(".app.localhost")
            || bare_lower == "0.0.0.0"
            || bare_lower == "[::1]"
            || bare_lower == "[::]"
            || bare_lower.starts_with("127.")
        {
            return false;
        }
        return true;
    }

    if scheme.eq_ignore_ascii_case("mailto") {
        let lower_rest = rest.to_ascii_lowercase();
        if rest.is_empty()
            || rest.starts_with('-')
            || rest.starts_with("//")
            || lower_rest.contains("attach=")
            || lower_rest.contains("attachment=")
        {
            return false;
        }
        return true;
    }

    false
}

/// Validates proxy server host & port safely (prevents CLI flag/rule injection).
pub fn is_valid_proxy_host(host: &str) -> bool {
    let t = host.trim();
    !t.is_empty()
        && !t.starts_with('-')
        && t.len() <= 253
        && t.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':' | '[' | ']'))
}

fn is_progressive_download_path(path: &str) -> bool {
    if path.starts_with("/download/") {
        return true;
    }
    if let Some(rest) = path.strip_prefix("/__eth/") {
        if let Some((tok, tail)) = rest.split_once('/') {
            return tok.len() == 64
                && tok.bytes().all(|b| b.is_ascii_hexdigit())
                && tail.starts_with("download/");
        }
    }
    false
}

/// Validates whether a WebView download URL is permitted.
/// Allows `blob:` and external `http:`/`https:`, while restricting `app.localhost` and `127.0.0.1`
/// strictly to progressive `/download/` endpoints and blocking all other loopback/local hosts.
pub fn is_allowed_download_url(url: &tauri::Url) -> bool {
    let scheme = url.scheme();
    if scheme.eq_ignore_ascii_case("blob") {
        return true;
    }
    if scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https") {
        let Some(host) = url.host_str() else {
            return false;
        };
        if host.is_empty() {
            return false;
        }
        let lower = host.to_ascii_lowercase();
        if lower == "app.localhost" || lower.ends_with(".app.localhost") {
            return url.path().starts_with("/download/");
        }
        if lower == "127.0.0.1" {
            return is_progressive_download_path(url.path());
        }
        if lower == "localhost"
            || lower.ends_with(".localhost")
            || lower == "0.0.0.0"
            || lower == "[::1]"
            || lower == "[::]"
            || lower.starts_with("127.")
        {
            return false;
        }
        return true;
    }
    false
}

/// Returns true if the extension corresponds to a dangerous executable, script, shortcut, or disk container.
pub fn is_dangerous_download_ext(ext: &str) -> bool {
    let normalized = ext.trim().trim_start_matches('.').to_ascii_lowercase();
    matches!(
        normalized.as_str(),
        "exe"
            | "msi"
            | "msp"
            | "bat"
            | "cmd"
            | "com"
            | "scr"
            | "pif"
            | "ps1"
            | "psm1"
            | "psd1"
            | "vbs"
            | "vbe"
            | "js"
            | "jse"
            | "wsf"
            | "wsh"
            | "hta"
            | "lnk"
            | "url"
            | "reg"
            | "cpl"
            | "inf"
            | "sct"
            | "pyw"
            | "pyz"
            | "pyzw"
            | "jar"
            | "dll"
            | "ocx"
            | "iso"
            | "img"
            | "vhd"
            | "vhdx"
            | "cab"
            | "chm"
            | "msc"
            | "appref-ms"
            | "application"
            | "svg"
            | "html"
            | "htm"
            | "xhtml"
            | "mht"
            | "mhtml"
            | "py"
            | "rb"
            | "pl"
            | "sh"
            | "bash"
            | "ps2"
            | "msh"
            | "jnlp"
            | "gadget"
            | "scf"
            | "settingcontent-ms"
            | "library-ms"
            | "searchconnector-ms"
            | "website"
            | "diagcab"
            | "xll"
            | "xlsm"
            | "docm"
            | "pptm"
            | "msix"
            | "appx"
            | "appimage"
            | "desktop"
            | "search-ms"
            | "run"
            | "zsh"
            | "fish"
            | "csh"
            | "ksh"
            | "deb"
            | "rpm"
            | "flatpakref"
            | "elf"
            | "so"
    )
}

fn is_bidi_override_char(c: char) -> bool {
    matches!(
        c,
        '\u{202A}'..='\u{202E}'
            | '\u{2066}'..='\u{2069}'
            | '\u{200E}'
            | '\u{200F}'
            | '\u{061C}'
    )
}

/// Sanitizes a downloaded filename: removes control/BiDi/path/invalid Windows chars
/// and neutralizes dangerous executable extensions by appending `.unsafe`.
pub fn sanitize_download_filename(raw_name: &str) -> String {
    let mut cleaned: String = raw_name
        .chars()
        .filter(|&c| {
            !c.is_control()
                && !is_bidi_override_char(c)
                && !matches!(c, '/' | '\\' | '<' | '>' | ':' | '"' | '|' | '?' | '*')
        })
        .collect();

    cleaned = cleaned.trim_matches(|c: char| c == '.' || c.is_whitespace()).to_string();
    if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        return "download.bin".to_string();
    }

    if let Some((_, ext)) = cleaned.rsplit_once('.') {
        if is_dangerous_download_ext(ext) {
            cleaned.push_str(".unsafe");
        }
    }

    cleaned
}

/// Sanitizes the filename component of a WebView2 download destination path while keeping the parent folder.
pub fn sanitize_download_destination(dest: &Path) -> PathBuf {
    let raw_name = dest
        .file_name()
        .and_then(|f| f.to_str())
        .unwrap_or("download.bin");
    let safe_name = sanitize_download_filename(raw_name);
    match dest.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.join(safe_name),
        _ => PathBuf::from(safe_name),
    }
}

/// Strict extension allowlist for `save_file` theme/config exports.
pub fn is_allowed_save_file_ext(ext: &str) -> bool {
    let normalized = ext.trim().trim_start_matches('.').to_ascii_lowercase();
    matches!(normalized.as_str(), "eth" | "css" | "json" | "eth-theme" | "txt")
}

/// Resolves a Windows system binary strictly inside `%SystemRoot%\System32` (never CWD or user PATH).
#[cfg(target_os = "windows")]
pub fn system_windows_binary(rel_under_system32: &str) -> PathBuf {
    let clean_rel = rel_under_system32.trim_start_matches(['/', '\\']);
    let sys_root = std::env::var_os("SystemRoot")
        .or_else(|| std::env::var_os("WINDIR"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    sys_root.join("System32").join(clean_rel)
}

pub fn is_valid_css_color(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 64 {
        return false;
    }
    if trimmed.contains([';', '{', '}', '\r', '\n', '\\']) {
        return false;
    }
    if trimmed.starts_with('#') {
        let hex = &trimmed[1..];
        return matches!(hex.len(), 3 | 4 | 6 | 8) && hex.chars().all(|c| c.is_ascii_hexdigit());
    }
    let lower = trimmed.to_ascii_lowercase();
    for prefix in ["rgb(", "rgba(", "hsl(", "hsla("] {
        if lower.starts_with(prefix) && lower.ends_with(')') {
            let inner = &lower[prefix.len()..lower.len() - 1];
            return !inner.is_empty()
                && inner
                    .chars()
                    .all(|c| c.is_ascii_digit() || matches!(c, ' ' | '.' | ',' | '%' | '/' | '-' | '+'));
        }
    }
    false
}

pub fn is_safe_css_var_name(k: &str) -> bool {
    let t = k.trim();
    t.starts_with("--")
        && t.len() >= 3
        && t.len() <= 80
        && t[2..].chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
}

pub fn is_safe_css_var_value(v: &str) -> bool {
    let t = v.trim();
    if t.is_empty() || t.len() > 256 {
        return false;
    }
    if t.chars().any(|c| c.is_control()) || t.contains([';', '{', '}', '\\', '<', '>']) {
        return false;
    }
    if t.contains("/*") || t.contains("*/") {
        return false;
    }
    let lower = t.to_ascii_lowercase();
    !lower.contains("@import")
        && !lower.contains("url(")
        && !lower.contains("expression(")
        && !lower.contains("javascript:")
        && !lower.contains("vbscript:")
}

pub fn is_safe_svg_text(svg: &str) -> bool {
    let cleaned: String = svg
        .chars()
        .filter(|&c| c != '\0' && (!c.is_control() || matches!(c, '\n' | '\r' | '\t')))
        .collect();
    let trimmed = cleaned.trim();
    let lower = trimmed.to_ascii_lowercase();
    if !lower.contains("<svg") || !lower.contains("</svg>") {
        return false;
    }
    let dangerous = [
        "<script",
        "<foreignobject",
        "<animate",
        "<set",
        "<iframe",
        "<object",
        "<embed",
        "<handler",
        "<listener",
        "javascript:",
        "vbscript:",
        "data:text/html",
        "http://",
        "https://",
        "//",
    ];
    if dangerous.iter().any(|pat| {
        if *pat == "//" {
            lower.contains("href=\"//")
                || lower.contains("href='//")
                || lower.contains("src=\"//")
                || lower.contains("src='//")
                || lower.contains("url(//")
                || lower.contains("url(\"//")
                || lower.contains("url('//")
        } else {
            lower.contains(pat)
        }
    }) {
        return false;
    }
    // Block any inline on*= event handler attributes (onload, onerror, onanimationstart, etc.)
    let bytes = lower.as_bytes();
    let mut i = 0;
    while i + 3 < bytes.len() {
        let is_attr_start = i > 0
            && (bytes[i - 1].is_ascii_whitespace() || bytes[i - 1] == b'/' || bytes[i - 1] == b'<')
            && bytes[i] == b'o'
            && bytes[i + 1] == b'n'
            && bytes[i + 2].is_ascii_alphabetic();
        if is_attr_start {
            let mut j = i + 2;
            while j < bytes.len() && bytes[j].is_ascii_alphanumeric() {
                j += 1;
            }
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            if j < bytes.len() && bytes[j] == b'=' {
                return false;
            }
        }
        i += 1;
    }
    true
}

pub fn validate_wallpaper_bytes(bytes: &[u8], ext: &str) -> bool {
    let norm = ext.trim().trim_start_matches('.').to_ascii_lowercase();
    match norm.as_str() {
        "png" => bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
        "jpg" | "jpeg" => bytes.len() >= 3 && bytes.starts_with(&[0xFF, 0xD8, 0xFF]),
        "gif" => bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a"),
        "webp" => bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP",
        "mp4" => bytes.len() >= 12 && &bytes[4..8] == b"ftyp",
        "webm" => bytes.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]),
        "svg" => std::str::from_utf8(bytes).map_or(false, is_safe_svg_text),
        _ => false,
    }
}

fn strip_css_comments_preserving_quotes(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = String::with_capacity(raw.len());
    let mut i = 0;
    let mut quote: Option<u8> = None;
    while i < bytes.len() {
        if let Some(q) = quote {
            out.push(bytes[i] as char);
            if bytes[i] == b'\\' && i + 1 < bytes.len() {
                i += 1;
                out.push(bytes[i] as char);
            } else if bytes[i] == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        if bytes[i] == b'\'' || bytes[i] == b'"' {
            quote = Some(bytes[i]);
            out.push(bytes[i] as char);
            i += 1;
            continue;
        }
        if bytes[i] == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            // Preserve special metadata header comments (`/* @wallpaper ... */`, `/* @mod ... */`, `/* @colorScheme ... */`, `/* @name ... */`)
            let rest = &raw[i..];
            if let Some(end_rel) = rest.find("*/") {
                let comment_body = &rest[..end_rel + 2];
                let lower_c = comment_body.to_ascii_lowercase();
                if lower_c.contains("@wallpaper")
                    || lower_c.contains("@mod")
                    || lower_c.contains("@colorscheme")
                    || lower_c.contains("@name")
                    || lower_c.contains("@author")
                    || lower_c.contains("@version")
                    || lower_c.contains("@description")
                {
                    out.push_str(comment_body);
                }
                i += end_rel + 2;
                continue;
            } else {
                break;
            }
        }
        out.push(bytes[i] as char);
        i += 1;
    }
    out
}

fn decode_simple_css_escapes(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '\\' && i + 1 < chars.len() {
            if chars[i + 1].is_ascii_hexdigit() {
                let mut hex = String::new();
                let mut j = i + 1;
                while j < chars.len() && hex.len() < 6 && chars[j].is_ascii_hexdigit() {
                    hex.push(chars[j]);
                    j += 1;
                }
                if j < chars.len() && chars[j].is_whitespace() {
                    j += 1;
                }
                if let Ok(cp) = u32::from_str_radix(&hex, 16) {
                    if let Some(ch) = char::from_u32(cp) {
                        out.push(ch);
                        i = j;
                        continue;
                    }
                }
            }
            out.push(chars[i + 1]);
            i += 2;
            continue;
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

fn is_safe_css_url_target(raw_inner: &str) -> bool {
    let decoded = decode_simple_css_escapes(raw_inner);
    let trimmed = decoded.trim().trim_matches('\'').trim_matches('"').trim();
    if trimmed.is_empty() {
        return true;
    }
    let compact: String = trimmed
        .chars()
        .filter(|c| !c.is_whitespace() && !c.is_control())
        .collect::<String>()
        .to_ascii_lowercase();
    if compact.starts_with("http://")
        || compact.starts_with("https://")
        || compact.starts_with("//")
        || compact.starts_with("javascript:")
        || compact.starts_with("vbscript:")
        || compact.starts_with("data:text/html")
    {
        return false;
    }
    if compact.starts_with("data:image/svg+xml") {
        let Some(comma_idx) = trimmed.find(',') else {
            return false;
        };
        let meta = trimmed[..comma_idx].to_ascii_lowercase();
        let body = trimmed[comma_idx + 1..].trim();
        let svg_str = if meta.contains(";base64") {
            use base64::Engine;
            let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(body) else {
                return false;
            };
            String::from_utf8_lossy(&bytes).into_owned()
        } else {
            body.to_string()
        };
        return is_safe_svg_text(&svg_str);
    }
    true
}

/// Multi-line, comment-aware & CSS-escape-aware CSS theme sanitizer.
/// Neutralizes `@import`, legacy IE CSS behaviors/expressions, and external/scripted `url(...)`.
pub fn sanitize_theme_css(raw: &str) -> String {
    let stripped = strip_css_comments_preserving_quotes(raw);
    let mut out = String::with_capacity(stripped.len());
    let lower = stripped.to_ascii_lowercase();
    let bytes = stripped.as_bytes();
    let lower_bytes = lower.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        // Block @import (outside strings/comments; case-insensitive)
        if lower_bytes[i..].starts_with(b"@import")
            && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric())
        {
            out.push_str("/* blocked external import */");
            i += 7;
            while i < bytes.len() && bytes[i] != b';' && bytes[i] != b'\n' && bytes[i] != b'}' {
                i += 1;
            }
            if i < bytes.len() && bytes[i] == b';' {
                i += 1;
            }
            continue;
        }

        // Block CSS backslash obfuscation of `@import` like `@\69 mport`
        if bytes[i] == b'@' {
            let slice_end = (i + 32).min(stripped.len());
            let mut look = &stripped[i..slice_end];
            while !look.is_char_boundary(look.len()) {
                look = &look[..look.len() - 1];
            }
            let dec_look = decode_simple_css_escapes(look).to_ascii_lowercase();
            let compact_look: String = dec_look.chars().filter(|c| !c.is_whitespace()).collect();
            if compact_look.starts_with("@import") {
                out.push_str("/* blocked external import */");
                while i < bytes.len() && bytes[i] != b';' && bytes[i] != b'\n' && bytes[i] != b'}' {
                    i += 1;
                }
                if i < bytes.len() && bytes[i] == b';' {
                    i += 1;
                }
                continue;
            }
        }

        // Block expression(, -moz-binding:, behavior:
        if lower_bytes[i..].starts_with(b"-moz-binding:") {
            out.push_str("/* blocked */");
            i += 13;
            continue;
        }
        if lower_bytes[i..].starts_with(b"behavior:") {
            out.push_str("/* blocked */");
            i += 9;
            continue;
        }
        if lower_bytes[i..].starts_with(b"expression(") {
            out.push_str("/* blocked */(");
            i += 11;
            continue;
        }

        // Handle multiline / escaped url(...)
        if lower_bytes[i..].starts_with(b"url(")
            && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric())
        {
            let mut j = i + 4;
            let mut q: Option<u8> = None;
            while j < bytes.len() {
                if let Some(qc) = q {
                    if bytes[j] == b'\\' && j + 1 < bytes.len() {
                        j += 2;
                        continue;
                    }
                    if bytes[j] == qc {
                        q = None;
                    }
                    j += 1;
                    continue;
                }
                if bytes[j] == b'\'' || bytes[j] == b'"' {
                    q = Some(bytes[j]);
                    j += 1;
                    continue;
                }
                if bytes[j] == b')' {
                    break;
                }
                j += 1;
            }
            if j < bytes.len() && bytes[j] == b')' {
                let inner = &stripped[i + 4..j];
                if is_safe_css_url_target(inner) {
                    out.push_str(&stripped[i..=j]);
                } else {
                    out.push_str("url(\"\")");
                }
                i = j + 1;
                continue;
            }
        }

        // Advance by one full UTF-8 char
        let ch = stripped[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn external_url_allowlist_blocks_dangerous_schemes() {
        assert!(is_safe_external_url("https://example.com/path?a=1#b"));
        assert!(is_safe_external_url("http://example.org:8080/page"));
        assert!(is_safe_external_url("mailto:user@example.com"));

        assert!(!is_safe_external_url("https://trusted.com@evil.com/login"));
        assert!(!is_safe_external_url("http://127.0.0.1:8080"));
        assert!(!is_safe_external_url("http://localhost:3000"));
        assert!(!is_safe_external_url("http://[::1]:8080"));
        assert!(!is_safe_external_url("https://app.localhost/ethernet/loader.js"));
        assert!(!is_safe_external_url("http://sub.app.localhost:8080/index.html"));
        assert!(!is_safe_external_url("file:///C:/Windows/win.ini"));
        assert!(!is_safe_external_url("tg://resolve?domain=durov"));
        assert!(!is_safe_external_url("ms-msdt:/id"));
        assert!(!is_safe_external_url("search-ms:query=test"));
        assert!(!is_safe_external_url("javascript:alert(1)"));
        assert!(!is_safe_external_url("\\\\attacker\\share\\file.exe"));
        assert!(!is_safe_external_url("https://evil.com/\" --flag"));
        assert!(!is_safe_external_url("https://evil.com\\foo"));
        assert!(!is_safe_external_url("mailto:user@example.com?attach=C:\\secret.txt"));
        assert!(!is_safe_external_url("https://"));
    }

    #[test]
    fn theme_css_sanitizer_blocks_multiline_and_escaped_exfil() {
        let multiline = "body {\n  background: url(\n    \"https://evil.example/leak\"\n  );\n}";
        let clean = sanitize_theme_css(multiline);
        assert!(!clean.contains("evil.example"));
        assert!(clean.contains("url(\"\")"));

        let commented_import = "/*x*/@import url('https://evil.example/x.css'); :root { --a: 1; }";
        let clean2 = sanitize_theme_css(commented_import);
        assert!(!clean2.to_ascii_lowercase().contains("@import"));
        assert!(!clean2.contains("evil.example"));

        let escaped = "body { background: url(\\68 ttps://evil.example/x); }";
        let clean3 = sanitize_theme_css(escaped);
        assert!(!clean3.contains("evil.example"));

        let local_wp = ":root { --custom-background: url('/ethernet/wallpapers/bg.png'); }";
        assert_eq!(sanitize_theme_css(local_wp), local_wp);
    }

    #[test]
    fn wallpaper_magic_bytes_and_color_validation() {
        assert!(validate_wallpaper_bytes(b"\x89PNG\r\n\x1a\nrest", "png"));
        assert!(!validate_wallpaper_bytes(b"not a png", "png"));
        assert!(!validate_wallpaper_bytes(b"<svg onload=alert(1)></svg>", "svg"));
        assert!(validate_wallpaper_bytes(b"<svg viewBox=\"0 0 10 10\"><rect/></svg>", "svg"));

        assert!(is_valid_css_color("#16171a"));
        assert!(is_valid_css_color("rgba(10, 20, 30, 0.5)"));
        assert!(!is_valid_css_color("#000; background-image: url(https://evil)"));
        assert!(!is_valid_css_color("rgb(1,2,3) url(x)"));
    }

    #[test]
    fn download_url_allowlist_restricts_app_localhost_and_unsafe_schemes() {
        let blob_url: tauri::Url = "blob:http://app.localhost/1234-5678".parse().unwrap();
        let sw_dl: tauri::Url = "http://app.localhost/download/file-99".parse().unwrap();
        let linux_dl: tauri::Url = "http://127.0.0.1:17489/download/file-99".parse().unwrap();
        let linux_tok_dl: tauri::Url = format!("http://127.0.0.1:17489/__eth/{}/download/file-99", "a".repeat(64)).parse().unwrap();
        let ext_https: tauri::Url = "https://cdn.example.org/archive.zip".parse().unwrap();
        let app_internal: tauri::Url = "http://app.localhost/ethernet/loader.js".parse().unwrap();
        let loopback_cfg: tauri::Url = "http://127.0.0.1:17489/ethernet/config.json".parse().unwrap();
        let localhost_secret: tauri::Url = "http://localhost:8080/secret".parse().unwrap();
        let app_scheme: tauri::Url = "app://localhost/index.html".parse().unwrap();
        let file_url: tauri::Url = "file:///C:/Windows/System32/cmd.exe".parse().unwrap();
        let data_url: tauri::Url = "data:text/html,<script>alert(1)</script>".parse().unwrap();

        assert!(is_allowed_download_url(&blob_url));
        assert!(is_allowed_download_url(&sw_dl));
        assert!(is_allowed_download_url(&linux_dl));
        assert!(is_allowed_download_url(&linux_tok_dl));
        assert!(is_allowed_download_url(&ext_https));
        assert!(!is_allowed_download_url(&app_internal));
        assert!(!is_allowed_download_url(&loopback_cfg));
        assert!(!is_allowed_download_url(&localhost_secret));
        assert!(!is_allowed_download_url(&app_scheme));
        assert!(!is_allowed_download_url(&file_url));
        assert!(!is_allowed_download_url(&data_url));
    }

    #[test]
    fn sanitize_download_filename_neutralizes_rlo_and_executables() {
        assert_eq!(
            sanitize_download_filename("invoice\u{202E}gpj.exe"),
            "invoicegpj.exe.unsafe"
        );
        assert_eq!(sanitize_download_filename("payload.PS1"), "payload.PS1.unsafe");
        assert_eq!(sanitize_download_filename("shortcut.lnk"), "shortcut.lnk.unsafe");
        assert_eq!(sanitize_download_filename("launcher.desktop"), "launcher.desktop.unsafe");
        assert_eq!(sanitize_download_filename("remote.search-ms"), "remote.search-ms.unsafe");
        assert_eq!(sanitize_download_filename("photo.png"), "photo.png");
        assert_eq!(sanitize_download_filename("theme.eth"), "theme.eth");
        assert_eq!(sanitize_download_filename("archive.zip"), "archive.zip");
        assert_eq!(sanitize_download_filename("..."), "download.bin");
        #[cfg(target_os = "windows")]
        assert_eq!(
            sanitize_download_destination(Path::new("C:\\Users\\wav\\Downloads\\run.bat")),
            PathBuf::from("C:\\Users\\wav\\Downloads\\run.bat.unsafe")
        );
        #[cfg(not(target_os = "windows"))]
        assert_eq!(
            sanitize_download_destination(Path::new("/tmp/downloads/run.bat")),
            PathBuf::from("/tmp/downloads/run.bat.unsafe")
        );
    }

    #[test]
    fn save_file_ext_allowlist() {
        assert!(is_allowed_save_file_ext("css"));
        assert!(is_allowed_save_file_ext(".ETH"));
        assert!(is_allowed_save_file_ext("json"));
        assert!(!is_allowed_save_file_ext("exe"));
        assert!(!is_allowed_save_file_ext("bat"));
        assert!(!is_allowed_save_file_ext("js"));
    }

    #[test]
    fn sanitize_name_blocks_traversal() {
        assert_eq!(sanitize_single_name("eth.css", &[".css", ".eth"]).unwrap(), "eth");
        assert!(sanitize_single_name("../secret", &[".css"]).is_err());
        assert!(sanitize_single_name("foo/bar", &[".css"]).is_err());
        assert!(sanitize_single_name("foo\\bar", &[".css"]).is_err());
        assert!(sanitize_single_name("C:test", &[".css"]).is_err());
        assert!(sanitize_single_name("..", &[".css"]).is_err());
    }

    #[test]
    fn contained_path_blocks_escape() {
        let tmp = std::env::temp_dir().join("eth_sec_test_dir");
        let _ = fs::create_dir_all(&tmp);
        assert!(resolve_contained_path(&tmp, "../outside.txt").is_none());
        assert!(resolve_contained_path(&tmp, "sub/../../outside.txt").is_none());
        assert!(resolve_contained_path(&tmp, "C:\\Windows\\win.ini").is_none());
        assert!(resolve_contained_path(&tmp, "valid/file.js").is_some());
        let _ = fs::remove_dir_all(&tmp);
    }
}
