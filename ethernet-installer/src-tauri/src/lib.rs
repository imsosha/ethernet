use std::collections::HashSet;
use std::fs::{self, File};
use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Emitter, WebviewWindow};

const DEFAULT_REPO: &str = "imsosha/ethernet";
const AUMID: &str = "org.ethernet.desktop";
const MAX_DOWNLOAD_BYTES: u64 = 512 * 1024 * 1024;
const MAX_ZIP_ENTRIES: usize = 25_000;
const MAX_UNCOMPRESSED_BYTES: u64 = 1024 * 1024 * 1024;

static INSTALL_IN_PROGRESS: AtomicBool = AtomicBool::new(false);

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallerConfig {
    pub install_dir: String,
    pub repo: String,
    pub last_version: Option<String>,
    pub last_variant_id: Option<String>,
    pub create_start_menu_shortcut: bool,
    pub create_desktop_shortcut: bool,
    pub installed_version: Option<String>,
    pub has_existing_exe: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseVariant {
    pub id: String,
    pub tag: String,
    pub version: String,
    pub release_name: String,
    pub channel: String,
    pub prerelease: bool,
    pub published_at: String,
    pub notes: String,
    pub label: String,
    pub asset_name: String,
    pub asset_kind: String,
    pub download_url: String,
    pub checksum_url: Option<String>,
    pub size: u64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallRequest {
    pub install_dir: String,
    pub version: String,
    pub variant_id: String,
    pub channel: String,
    pub asset_name: String,
    pub asset_kind: String,
    pub download_url: String,
    pub checksum_url: Option<String>,
    pub create_start_menu_shortcut: bool,
    pub create_desktop_shortcut: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ProgressEvent {
    stage: String,
    percent: f64,
    downloaded_bytes: u64,
    total_bytes: u64,
    speed_bps: u64,
    message: String,
    detail: String,
}

#[derive(Debug, Clone, Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
    size: u64,
}

#[derive(Debug, Clone, Deserialize)]
struct GithubRelease {
    tag_name: String,
    name: Option<String>,
    body: Option<String>,
    draft: Option<bool>,
    prerelease: Option<bool>,
    published_at: Option<String>,
    assets: Vec<GithubAsset>,
}

fn default_install_dir() -> PathBuf {
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        PathBuf::from(local).join("Ethernet")
    } else if let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) {
        PathBuf::from(home).join("Ethernet")
    } else {
        PathBuf::from("Ethernet")
    }
}

fn installer_config_path() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .or_else(|| std::env::var_os("XDG_CONFIG_HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(default_install_dir);
    base.join(AUMID).join("installer.json")
}

pub fn detect_installed_version(dir: &Path) -> (Option<String>, bool) {
    let has_exe = dir.join("ethernet.exe").is_file();
    let manifest_path = dir.join("release-manifest.json");
    if let Ok(raw) = fs::read_to_string(&manifest_path) {
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) {
            if let Some(ver) = val.get("version").and_then(|v| v.as_str()) {
                let clean = ver.trim().trim_start_matches(['v', 'V']);
                if !clean.is_empty() {
                    return (Some(clean.to_string()), has_exe);
                }
            }
        }
    }
    (None, has_exe)
}

fn read_config_from_disk() -> InstallerConfig {
    let default_dir = default_install_dir();
    let cfg_path = installer_config_path();
    let mut cfg = InstallerConfig {
        install_dir: default_dir.to_string_lossy().into_owned(),
        repo: DEFAULT_REPO.to_string(),
        last_version: None,
        last_variant_id: None,
        create_start_menu_shortcut: true,
        create_desktop_shortcut: false,
        installed_version: None,
        has_existing_exe: false,
    };

    if let Ok(raw) = fs::read_to_string(&cfg_path) {
        if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&raw) {
            if let Some(s) = parsed.get("installDir").and_then(|v| v.as_str()) {
                let trimmed = s.trim();
                let candidate = PathBuf::from(trimmed);
                if !trimmed.is_empty() && validate_install_dir(&candidate).is_ok() {
                    cfg.install_dir = trimmed.to_string();
                }
            }
            if let Some(s) = parsed.get("repo").and_then(|v| v.as_str()) {
                if validate_repo_slug(s) {
                    cfg.repo = s.trim().to_string();
                }
            }
            cfg.last_version = parsed
                .get("lastVersion")
                .and_then(|v| v.as_str())
                .map(str::to_string);
            cfg.last_variant_id = parsed
                .get("lastVariantId")
                .and_then(|v| v.as_str())
                .map(str::to_string);
            if let Some(b) = parsed
                .get("createStartMenuShortcut")
                .and_then(|v| v.as_bool())
            {
                cfg.create_start_menu_shortcut = b;
            }
            if let Some(b) = parsed.get("createDesktopShortcut").and_then(|v| v.as_bool()) {
                cfg.create_desktop_shortcut = b;
            }
        }
    }

    let (ver, has_exe) = detect_installed_version(Path::new(&cfg.install_dir));
    cfg.installed_version = ver;
    cfg.has_existing_exe = has_exe;
    cfg
}

fn write_config_to_disk(cfg: &InstallerConfig) -> Result<(), String> {
    let cfg_path = installer_config_path();
    if let Some(parent) = cfg_path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Failed to create config dir: {e}"))?;
    }
    let json = serde_json::json!({
        "installDir": cfg.install_dir,
        "repo": cfg.repo,
        "lastVersion": cfg.last_version,
        "lastVariantId": cfg.last_variant_id,
        "createStartMenuShortcut": cfg.create_start_menu_shortcut,
        "createDesktopShortcut": cfg.create_desktop_shortcut,
    });
    let payload = serde_json::to_string_pretty(&json).map_err(|e| e.to_string())?;
    fs::write(&cfg_path, payload).map_err(|e| format!("Failed to save config: {e}"))
}

fn validate_repo_slug(repo: &str) -> bool {
    let trimmed = repo.trim();
    let Some((owner, name)) = trimmed.split_once('/') else {
        return false;
    };
    !owner.is_empty()
        && !name.is_empty()
        && !name.contains('/')
        && owner
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.')
}

pub fn is_allowed_initial_release_url(raw_url: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(raw_url.trim()) else {
        return false;
    };
    if url.scheme() != "https" || url.port().is_some() {
        return false;
    }
    if !url.username().is_empty() || url.password().is_some() {
        return false;
    }
    let Some(host) = url.host_str() else {
        return false;
    };
    host.eq_ignore_ascii_case("github.com")
        && url.path().starts_with("/imsosha/ethernet/releases/download/")
}

pub fn is_allowed_github_download_url(raw_url: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(raw_url.trim()) else {
        return false;
    };
    if url.scheme() != "https" || url.port().is_some() {
        return false;
    }
    if !url.username().is_empty() || url.password().is_some() {
        return false;
    }
    let Some(host) = url.host_str() else {
        return false;
    };
    let host_l = host.to_ascii_lowercase();
    matches!(
        host_l.as_str(),
        "github.com"
            | "objects.githubusercontent.com"
            | "release-assets.githubusercontent.com"
            | "github-releases.githubusercontent.com"
            | "raw.githubusercontent.com"
    )
}

fn is_allowed_github_api_url(url: &reqwest::Url) -> bool {
    if url.scheme() != "https" || url.port().is_some() {
        return false;
    }
    if !url.username().is_empty() || url.password().is_some() {
        return false;
    }
    url.host_str()
        .map(|h| h.eq_ignore_ascii_case("api.github.com"))
        .unwrap_or(false)
}

fn is_allowed_installer_navigation(url: &tauri::Url) -> bool {
    if url.as_str() == "about:blank" {
        return true;
    }
    matches!(url.scheme(), "tauri" | "http" | "https")
        && url.host_str() == Some("tauri.localhost")
}

fn classify_channel(tag: &str, prerelease: bool) -> String {
    let lower = tag.to_ascii_lowercase();
    if lower.contains("nightly") || lower.contains("canary") {
        "nightly".to_string()
    } else if prerelease || lower.contains("beta") || lower.contains("rc") || lower.contains("alpha") {
        "beta".to_string()
    } else {
        "stable".to_string()
    }
}

fn format_variant_label(asset_name: &str, kind: &str) -> String {
    let lower = asset_name.to_ascii_lowercase();
    if kind == "zip" {
        let stem = asset_name.strip_suffix(".zip").unwrap_or(asset_name);
        if let Some(pos) = stem.to_ascii_lowercase().find("windows-x64-") {
            let suffix = &stem[pos + "windows-x64-".len()..];
            if !suffix.is_empty() {
                return format!("Windows x64 ({})", suffix);
            }
        }
        if lower.contains("portable") {
            return "Windows x64 (Portable ZIP)".to_string();
        }
        return "Windows x64 (Standard ZIP)".to_string();
    }
    if lower.ends_with(".exe") {
        if lower.contains("installer") || lower.contains("setup") {
            return "Windows x64 (Installer EXE)".to_string();
        }
        return "Windows x64 (Standalone EXE)".to_string();
    }
    asset_name.to_string()
}

fn extract_windows_variants(releases: &[GithubRelease]) -> Vec<ReleaseVariant> {
    let mut out = Vec::new();
    for rel in releases {
        if rel.draft.unwrap_or(false) {
            continue;
        }
        let version = rel.tag_name.trim().trim_start_matches(['v', 'V']).to_string();
        let release_name = rel
            .name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&rel.tag_name)
            .to_string();
        let prerelease = rel.prerelease.unwrap_or(false);
        let channel = classify_channel(&rel.tag_name, prerelease);
        let published_at = rel.published_at.clone().unwrap_or_default();
        let notes = rel.body.clone().unwrap_or_default();

        let checksum_url = rel
            .assets
            .iter()
            .find(|a| {
                let l = a.name.to_ascii_lowercase();
                l == "checksums.sha256" || l.ends_with(".sha256")
            })
            .map(|a| a.browser_download_url.clone());

        let mut zip_assets = Vec::new();
        let mut exe_assets = Vec::new();

        for asset in &rel.assets {
            let l = asset.name.to_ascii_lowercase();
            if l.ends_with(".sha256") || l == "release-manifest.json" || l.ends_with(".sig") {
                continue;
            }
            if l.contains("linux")
                || l.contains("macos")
                || l.contains("darwin")
                || l.ends_with(".tar.gz")
                || l.ends_with(".dmg")
                || l.ends_with(".appimage")
            {
                continue;
            }
            if l.ends_with(".zip") {
                zip_assets.push((asset, "zip"));
            } else if l.ends_with(".exe") && !l.contains("installer") && !l.contains("setup") {
                exe_assets.push((asset, "exe"));
            }
        }

        for (asset, kind) in zip_assets.into_iter().chain(exe_assets.into_iter()) {
            let label = format_variant_label(&asset.name, kind);
            let id = format!("{}::{}", rel.tag_name, asset.name);
            out.push(ReleaseVariant {
                id,
                tag: rel.tag_name.clone(),
                version: version.clone(),
                release_name: release_name.clone(),
                channel: channel.clone(),
                prerelease,
                published_at: published_at.clone(),
                notes: notes.clone(),
                label,
                asset_name: asset.name.clone(),
                asset_kind: kind.to_string(),
                download_url: asset.browser_download_url.clone(),
                checksum_url: checksum_url.clone(),
                size: asset.size,
            });
        }
    }
    out
}

pub fn parse_checksum_file(content: &str, asset_name: &str) -> Option<String> {
    let target_name = Path::new(asset_name)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(asset_name)
        .trim();

    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut parts = trimmed.splitn(2, char::is_whitespace);
        let hash_raw = parts.next()?.trim();
        let file_raw = parts
            .next()
            .unwrap_or("")
            .trim()
            .trim_start_matches('*')
            .trim();
        let file_base = Path::new(file_raw)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(file_raw);
        if hash_raw.len() == 64
            && hash_raw.chars().all(|c| c.is_ascii_hexdigit())
            && file_base.eq_ignore_ascii_case(target_name)
        {
            return Some(hash_raw.to_ascii_lowercase());
        }
    }
    None
}

pub fn sanitize_zip_entry(raw_name: &str, strip_prefix: Option<&str>) -> Option<PathBuf> {
    let normalized = raw_name.replace('\\', "/");
    if normalized.starts_with('/') {
        return None;
    }
    let stripped = if let Some(prefix) = strip_prefix {
        normalized.strip_prefix(prefix).unwrap_or(&normalized)
    } else {
        normalized.as_str()
    };
    if stripped.is_empty() || stripped.starts_with('/') {
        return None;
    }

    let mut clean = PathBuf::new();
    for comp in Path::new(stripped).components() {
        match comp {
            Component::Normal(part) => clean.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    if clean.as_os_str().is_empty() {
        None
    } else {
        Some(clean)
    }
}

pub fn should_preserve_user_path(rel_path: &Path, dest_file: &Path) -> bool {
    if !dest_file.exists() {
        return false;
    }
    let normalized = rel_path.to_string_lossy().replace('\\', "/").to_ascii_lowercase();
    normalized == "ethernet-settings.json"
        || normalized.starts_with("wallpapers/")
        || normalized.starts_with("plugins/")
        || normalized.starts_with("themes/")
        || normalized.starts_with("translations/")
        || normalized.starts_with("transcriptions/")
}

pub fn validate_install_dir(dir: &Path) -> Result<(), String> {
    if dir.as_os_str().is_empty() {
        return Err("Выберите папку установки".to_string());
    }
    let s = dir.to_string_lossy().trim().to_string();
    if s.is_empty() || s.contains('\0') {
        return Err("Некорректный путь установки".to_string());
    }
    if s.starts_with(r"\\") || s.starts_with("//") {
        return Err("Сетевые и UNC-пути не допускаются".to_string());
    }
    if !dir.is_absolute() {
        return Err("Путь установки должен быть абсолютным".to_string());
    }
    let mut has_normal_segment = false;
    for comp in dir.components() {
        match comp {
            Component::ParentDir => {
                return Err("Путь установки не должен содержать '..'".to_string());
            }
            Component::Normal(_) => {
                has_normal_segment = true;
            }
            Component::Prefix(_) | Component::RootDir | Component::CurDir => {}
        }
    }
    if !has_normal_segment || (s.len() <= 3 && s.ends_with(['\\', '/'])) {
        return Err("Нельзя устанавливать в корень диска".to_string());
    }
    let lower = s
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_ascii_lowercase();
    if let Some(sys_root) = std::env::var_os("SystemRoot") {
        let sys_l = sys_root
            .to_string_lossy()
            .replace('/', "\\")
            .trim_end_matches('\\')
            .to_ascii_lowercase();
        if !sys_l.is_empty() && (lower == sys_l || lower.starts_with(&format!("{sys_l}\\"))) {
            return Err("Системная папка Windows защищена".to_string());
        }
    }
    if lower == "c:\\windows"
        || lower.starts_with("c:\\windows\\")
        || lower.contains("\\program files\\windowsapps")
        || lower.contains("\\program files (x86)\\windows")
        || lower.contains("\\program files\\windows")
    {
        return Err("Системная папка Windows защищена".to_string());
    }
    Ok(())
}

fn detect_single_top_wrapper(entry_names: &[String]) -> Option<String> {
    let mut top_names = HashSet::new();
    for name in entry_names {
        let norm = name.replace('\\', "/");
        let trimmed = norm.trim_matches('/');
        if trimmed.is_empty() {
            continue;
        }
        let first = trimmed.split('/').next()?;
        top_names.insert(first.to_string());
        if top_names.len() > 1 {
            return None;
        }
    }
    let only = top_names.into_iter().next()?;
    if entry_names
        .iter()
        .any(|n| n.replace('\\', "/").starts_with(&format!("{only}/")))
        && !matches!(
            only.to_ascii_lowercase().as_str(),
            "client" | "themes" | "plugins" | "wallpapers"
        )
    {
        Some(format!("{only}/"))
    } else {
        None
    }
}

fn extract_zip_archive(zip_path: &Path, dest_dir: &Path) -> Result<usize, String> {
    use io::{Read, Write};

    let file = File::open(zip_path).map_err(|e| format!("Не удалось открыть архив: {e}"))?;
    let mut archive =
        zip::ZipArchive::new(file).map_err(|e| format!("Повреждённый ZIP-архив: {e}"))?;

    if archive.len() > MAX_ZIP_ENTRIES {
        return Err(format!(
            "Архив содержит слишком много элементов ({} > {})",
            archive.len(),
            MAX_ZIP_ENTRIES
        ));
    }

    let mut raw_names = Vec::with_capacity(archive.len());
    for i in 0..archive.len() {
        let entry = archive.by_index(i).map_err(|e| format!("Ошибка ZIP: {e}"))?;
        raw_names.push(entry.name().to_string());
    }
    let strip_prefix = detect_single_top_wrapper(&raw_names);

    let mut extracted_count = 0usize;
    let mut total_uncompressed: u64 = 0;
    let mut copy_buf = vec![0u8; 64 * 1024];

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| format!("Ошибка ZIP: {e}"))?;
        if entry
            .unix_mode()
            .map(|m| (m & 0o170000) == 0o120000)
            .unwrap_or(false)
        {
            continue;
        }
        let Some(rel_path) = sanitize_zip_entry(entry.name(), strip_prefix.as_deref()) else {
            continue;
        };
        let target = dest_dir.join(&rel_path);

        if let Ok(meta) = fs::symlink_metadata(&target) {
            if meta.file_type().is_symlink() {
                continue;
            }
        }

        if entry.is_dir() {
            fs::create_dir_all(&target).map_err(|e| format!("Ошибка создания папки: {e}"))?;
            continue;
        }

        if entry.size() > MAX_UNCOMPRESSED_BYTES {
            return Err("Файл в архиве превышает допустимый размер".to_string());
        }

        if should_preserve_user_path(&rel_path, &target) {
            continue;
        }

        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("Ошибка создания папки: {e}"))?;
        }
        let mut out_file =
            File::create(&target).map_err(|e| format!("Не удалось записать файл {}: {e}", rel_path.display()))?;
        loop {
            let n = entry
                .read(&mut copy_buf)
                .map_err(|e| format!("Ошибка распаковки {}: {e}", rel_path.display()))?;
            if n == 0 {
                break;
            }
            total_uncompressed = total_uncompressed.saturating_add(n as u64);
            if total_uncompressed > MAX_UNCOMPRESSED_BYTES {
                return Err("Распакованный размер архива превышает допустимый лимит (1 ГБ)".to_string());
            }
            out_file
                .write_all(&copy_buf[..n])
                .map_err(|e| format!("Ошибка записи {}: {e}", rel_path.display()))?;
        }
        extracted_count += 1;
    }

    Ok(extracted_count)
}

#[cfg(target_os = "windows")]
fn stop_running_ethernet_in_dir(install_dir: &Path) {
    use std::os::windows::process::CommandExt;
    let target_exe = install_dir
        .join("ethernet.exe")
        .to_string_lossy()
        .to_ascii_lowercase();
    let script = "$t = $env:ETH_TARGET_EXE; Get-Process ethernet -ErrorAction SilentlyContinue | Where-Object { $_.Path -and $_.Path.ToLowerInvariant() -eq $t } | Stop-Process -Force";
    let win_dir = std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    let ps = win_dir.join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    let _ = std::process::Command::new(ps)
        .env("ETH_TARGET_EXE", &target_exe)
        .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", script])
        .creation_flags(0x0800_0000)
        .output();
    std::thread::sleep(Duration::from_millis(250));
}

#[cfg(not(target_os = "windows"))]
fn stop_running_ethernet_in_dir(_install_dir: &Path) {}

#[cfg(target_os = "windows")]
fn create_windows_shortcut(lnk_path: &Path, exe_path: &Path, icon_path: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;

    let ps_script = r#"
$ErrorActionPreference = 'Stop'
$src = @"
using System;
using System.Runtime.InteropServices;
using System.Runtime.InteropServices.ComTypes;
using System.Text;

public static class EthInstallerShortcut {
  [ComImport, Guid("00021401-0000-0000-C000-000000000046")]
  private class CShellLink {}

  [ComImport, InterfaceType(ComInterfaceType.InterfaceIsIUnknown), Guid("000214F9-0000-0000-C000-000000000046")]
  private interface IShellLinkW {
    void GetPath([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder pszFile, int cchMaxPath, IntPtr pfd, int fFlags);
    void GetIDList(out IntPtr ppidl);
    void SetIDList(IntPtr pidl);
    void GetDescription([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder pszName, int cchMaxName);
    void SetDescription([MarshalAs(UnmanagedType.LPWStr)] string pszName);
    void GetWorkingDirectory([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder pszDir, int cchMaxPath);
    void SetWorkingDirectory([MarshalAs(UnmanagedType.LPWStr)] string pszDir);
    void GetArguments([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder pszArgs, int cchMaxPath);
    void SetArguments([MarshalAs(UnmanagedType.LPWStr)] string pszArgs);
    void GetHotkey(out short pwHotkey);
    void SetHotkey(short wHotkey);
    void GetShowCmd(out int piShowCmd);
    void SetShowCmd(int iShowCmd);
    void GetIconLocation([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder pszIconPath, int cchIconPath, out int piIcon);
    void SetIconLocation([MarshalAs(UnmanagedType.LPWStr)] string pszIconPath, int iIcon);
    void SetRelativePath([MarshalAs(UnmanagedType.LPWStr)] string pszPathRel, int dwReserved);
    void Resolve(IntPtr hwnd, int fFlags);
    void SetPath([MarshalAs(UnmanagedType.LPWStr)] string pszFile);
  }

  [StructLayout(LayoutKind.Sequential, Pack = 4)]
  private struct PROPERTYKEY {
    public Guid fmtid;
    public uint pid;
  }

  [StructLayout(LayoutKind.Sequential)]
  private struct PROPVARIANT {
    public ushort vt;
    public ushort wReserved1;
    public ushort wReserved2;
    public ushort wReserved3;
    public IntPtr ptr;
    public IntPtr ptr2;
  }

  [ComImport, InterfaceType(ComInterfaceType.InterfaceIsIUnknown), Guid("886D8EEB-8CF2-4446-8D02-CDBA1DBDCF99")]
  private interface IPropertyStore {
    uint GetCount(out uint cProps);
    uint GetAt(uint iProp, out PROPERTYKEY pkey);
    uint GetValue(ref PROPERTYKEY key, out PROPVARIANT pv);
    uint SetValue(ref PROPERTYKEY key, ref PROPVARIANT pv);
    uint Commit();
  }

  public static void Create(string lnkPath, string exePath, string iconPath, string aumid) {
    var link = (IShellLinkW)new CShellLink();
    link.SetPath(exePath);
    var dir = System.IO.Path.GetDirectoryName(exePath);
    if (!string.IsNullOrEmpty(dir)) link.SetWorkingDirectory(dir);
    if (!string.IsNullOrEmpty(iconPath)) link.SetIconLocation(iconPath, 0);
    link.SetDescription("Ethernet Telegram Desktop");

    var store = (IPropertyStore)link;
    var key = new PROPERTYKEY { fmtid = new Guid("9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3"), pid = 5 };
    var pv = new PROPVARIANT { vt = 31, ptr = Marshal.StringToCoTaskMemUni(aumid) };
    try {
      store.SetValue(ref key, ref pv);
      store.Commit();
    } finally {
      if (pv.ptr != IntPtr.Zero) Marshal.FreeCoTaskMem(pv.ptr);
    }

    var pf = (IPersistFile)link;
    pf.Save(lnkPath, true);
  }
}
"@
Add-Type -TypeDefinition $src -Language CSharp
$parent = Split-Path -Parent $env:ETH_LNK_PATH
if (-not (Test-Path -LiteralPath $parent)) { New-Item -ItemType Directory -Path $parent -Force | Out-Null }
[EthInstallerShortcut]::Create($env:ETH_LNK_PATH, $env:ETH_EXE_PATH, $env:ETH_ICON_PATH, $env:ETH_AUMID)
"#;

    let win_dir = std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    let ps = win_dir.join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    let out = std::process::Command::new(ps)
        .env("ETH_LNK_PATH", lnk_path.to_string_lossy().as_ref())
        .env("ETH_EXE_PATH", exe_path.to_string_lossy().as_ref())
        .env("ETH_ICON_PATH", icon_path.to_string_lossy().as_ref())
        .env("ETH_AUMID", AUMID)
        .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", ps_script])
        .creation_flags(0x0800_0000)
        .output()
        .map_err(|e| format!("PowerShell shortcut error: {e}"))?;

    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).into_owned());
    }
    Ok(())
}

#[cfg(not(target_os = "windows"))]
fn create_windows_shortcut(_lnk_path: &Path, _exe_path: &Path, _icon_path: &Path) -> Result<(), String> {
    Ok(())
}

fn emit_progress(app: &AppHandle, ev: ProgressEvent) {
    let _ = app.emit("installer:progress", ev);
}

pub mod commands {
    use super::*;

    #[tauri::command]
    pub fn get_installer_config() -> InstallerConfig {
        read_config_from_disk()
    }

    #[tauri::command]
    pub fn save_installer_config(
        install_dir: String,
        create_start_menu_shortcut: bool,
        create_desktop_shortcut: bool,
    ) -> Result<InstallerConfig, String> {
        let dir = PathBuf::from(install_dir.trim());
        validate_install_dir(&dir)?;
        let mut cfg = read_config_from_disk();
        cfg.install_dir = dir.to_string_lossy().into_owned();
        cfg.create_start_menu_shortcut = create_start_menu_shortcut;
        cfg.create_desktop_shortcut = create_desktop_shortcut;
        write_config_to_disk(&cfg)?;
        let (ver, has_exe) = detect_installed_version(&dir);
        cfg.installed_version = ver;
        cfg.has_existing_exe = has_exe;
        Ok(cfg)
    }

    #[tauri::command]
    pub async fn pick_install_dir(current_dir: Option<String>) -> Result<Option<String>, String> {
        let start_dir = current_dir
            .map(PathBuf::from)
            .filter(|p| p.exists())
            .unwrap_or_else(default_install_dir);

        let picked = tokio::task::spawn_blocking(move || {
            rfd::FileDialog::new()
                .set_title("Выберите папку для установки Ethernet")
                .set_directory(&start_dir)
                .pick_folder()
        })
        .await
        .map_err(|e| e.to_string())?;

        Ok(picked.map(|p| p.to_string_lossy().into_owned()))
    }

    #[tauri::command]
    pub async fn fetch_releases(repo: Option<String>) -> Result<Vec<ReleaseVariant>, String> {
        let target_repo = repo
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(DEFAULT_REPO)
            .to_string();

        if !validate_repo_slug(&target_repo) {
            return Err("Некорректный формат репозитория GitHub".to_string());
        }

        let url = format!("https://api.github.com/repos/{target_repo}/releases?per_page=15");
        let client = reqwest::Client::builder()
            .user_agent("Ethernet-Installer/1.0")
            .min_tls_version(reqwest::tls::Version::TLS_1_2)
            .redirect(reqwest::redirect::Policy::custom(|attempt| {
                if attempt.previous().len() >= 3 || !is_allowed_github_api_url(attempt.url()) {
                    attempt.stop()
                } else {
                    attempt.follow()
                }
            }))
            .timeout(Duration::from_secs(20))
            .build()
            .map_err(|e| format!("HTTP client error: {e}"))?;

        let resp = client
            .get(&url)
            .header("Accept", "application/vnd.github+json")
            .send()
            .await
            .map_err(|e| format!("Не удалось подключиться к GitHub: {e}"))?;

        if !resp.status().is_success() {
            return Err(format!("GitHub API вернул статус {}", resp.status()));
        }

        let releases: Vec<GithubRelease> = resp
            .json()
            .await
            .map_err(|e| format!("Не удалось разобрать список релизов: {e}"))?;

        let variants = extract_windows_variants(&releases);
        if variants.is_empty() {
            return Err("В релизах GitHub пока нет доступных сборок для Windows".to_string());
        }
        Ok(variants)
    }

    struct InstallGuard;
    impl Drop for InstallGuard {
        fn drop(&mut self) {
            INSTALL_IN_PROGRESS.store(false, Ordering::SeqCst);
        }
    }

    #[tauri::command]
    pub async fn start_install(app: AppHandle, request: InstallRequest) -> Result<InstallerConfig, String> {
        if INSTALL_IN_PROGRESS.swap(true, Ordering::SeqCst) {
            return Err("Установка уже выполняется".to_string());
        }
        let _guard = InstallGuard;

        if !is_allowed_initial_release_url(&request.download_url) {
            return Err("Недопустимый URL загрузки (разрешены только официальные релизы imsosha/ethernet на GitHub)".to_string());
        }
        let Some(ref csum_url) = request.checksum_url else {
            return Err("Отсутствует URL файла контрольных сумм SHA-256 — установка без проверки запрещена".to_string());
        };
        if !is_allowed_initial_release_url(csum_url) {
            return Err("Недопустимый URL файла контрольных сумм (разрешены только официальные релизы imsosha/ethernet)".to_string());
        }

        let install_dir = PathBuf::from(request.install_dir.trim());
        validate_install_dir(&install_dir)?;

        let mut cfg = read_config_from_disk();
        cfg.install_dir = install_dir.to_string_lossy().into_owned();
        cfg.last_version = Some(request.version.clone());
        cfg.last_variant_id = Some(request.variant_id.clone());
        cfg.create_start_menu_shortcut = request.create_start_menu_shortcut;
        cfg.create_desktop_shortcut = request.create_desktop_shortcut;
        write_config_to_disk(&cfg)?;

        emit_progress(
            &app,
            ProgressEvent {
                stage: "prepare".to_string(),
                percent: 4.0,
                downloaded_bytes: 0,
                total_bytes: 0,
                speed_bps: 0,
                message: "Подготовка папки установки...".to_string(),
                detail: cfg.install_dir.clone(),
            },
        );

        fs::create_dir_all(&install_dir)
            .map_err(|e| format!("Не удалось создать папку установки: {e}"))?;

        if install_dir.join("ethernet.exe").exists() {
            let stop_dir = install_dir.clone();
            let _ = tokio::task::spawn_blocking(move || stop_running_ethernet_in_dir(&stop_dir)).await;
        }

        let tmp_path = install_dir.join(".ethernet-download.tmp");
        if tmp_path.exists() {
            let _ = fs::remove_file(&tmp_path);
        }

        let client = reqwest::Client::builder()
            .user_agent("Ethernet-Installer/1.0")
            .min_tls_version(reqwest::tls::Version::TLS_1_2)
            .redirect(reqwest::redirect::Policy::custom(|attempt| {
                if attempt.previous().len() >= 5
                    || !is_allowed_github_download_url(attempt.url().as_str())
                {
                    attempt.stop()
                } else {
                    attempt.follow()
                }
            }))
            .connect_timeout(Duration::from_secs(20))
            .build()
            .map_err(|e| format!("Ошибка HTTP-клиента: {e}"))?;

        emit_progress(
            &app,
            ProgressEvent {
                stage: "download".to_string(),
                percent: 6.0,
                downloaded_bytes: 0,
                total_bytes: 0,
                speed_bps: 0,
                message: format!("Загрузка {}...", request.asset_name),
                detail: format!("Версия v{}", request.version),
            },
        );

        let resp = client
            .get(&request.download_url)
            .send()
            .await
            .map_err(|e| format!("Ошибка загрузки файла: {e}"))?;

        if !resp.status().is_success() {
            return Err(format!("Сервер загрузки вернул код {}", resp.status()));
        }
        if !is_allowed_github_download_url(resp.url().as_str()) {
            return Err("Конечный URL загрузки не входит в доверенный список GitHub".to_string());
        }

        let total_bytes = resp.content_length().unwrap_or(0);
        if total_bytes > MAX_DOWNLOAD_BYTES {
            return Err(format!(
                "Размер файла ({total_bytes} байт) превышает лимит загрузки (512 МБ)"
            ));
        }
        let mut out_file = File::create(&tmp_path)
            .map_err(|e| format!("Не удалось создать временный файл: {e}"))?;
        let mut hasher = Sha256::new();
        let mut downloaded: u64 = 0;
        let started_at = Instant::now();
        let mut last_emit = Instant::now();
        let mut stream = resp.bytes_stream();

        while let Some(chunk_res) = stream.next().await {
            let chunk = chunk_res.map_err(|e| {
                let _ = fs::remove_file(&tmp_path);
                format!("Сбой при скачивании потока: {e}")
            })?;
            downloaded = downloaded.saturating_add(chunk.len() as u64);
            if downloaded > MAX_DOWNLOAD_BYTES {
                let _ = fs::remove_file(&tmp_path);
                return Err("Размер загруженного файла превысил лимит безопасности (512 МБ)".to_string());
            }
            use io::Write;
            out_file.write_all(&chunk).map_err(|e| {
                let _ = fs::remove_file(&tmp_path);
                format!("Ошибка записи на диск: {e}")
            })?;
            hasher.update(&chunk);

            if last_emit.elapsed() >= Duration::from_millis(80) || (total_bytes > 0 && downloaded >= total_bytes) {
                let elapsed = started_at.elapsed().as_secs_f64().max(0.05);
                let speed_bps = (downloaded as f64 / elapsed) as u64;
                let pct = if total_bytes > 0 {
                    6.0 + (downloaded as f64 / total_bytes as f64) * 64.0
                } else {
                    35.0
                };
                emit_progress(
                    &app,
                    ProgressEvent {
                        stage: "download".to_string(),
                        percent: pct.min(70.0),
                        downloaded_bytes: downloaded,
                        total_bytes,
                        speed_bps,
                        message: format!("Загрузка {}...", request.asset_name),
                        detail: format!("Версия v{}", request.version),
                    },
                );
                last_emit = Instant::now();
            }
        }
        drop(out_file);

        let actual_sha256 = hex::encode(hasher.finalize());

        emit_progress(
            &app,
            ProgressEvent {
                stage: "verify".to_string(),
                percent: 74.0,
                downloaded_bytes: downloaded,
                total_bytes: total_bytes.max(downloaded),
                speed_bps: 0,
                message: "Проверка контрольной суммы SHA-256...".to_string(),
                detail: actual_sha256[..16].to_string(),
            },
        );

        let csum_resp = client.get(csum_url).send().await.map_err(|e| {
            let _ = fs::remove_file(&tmp_path);
            format!("Не удалось загрузить checksums.sha256: {e}")
        })?;
        if !csum_resp.status().is_success() {
            let _ = fs::remove_file(&tmp_path);
            return Err(format!(
                "Не удалось получить checksums.sha256 (HTTP {})",
                csum_resp.status()
            ));
        }
        if !is_allowed_github_download_url(csum_resp.url().as_str()) {
            let _ = fs::remove_file(&tmp_path);
            return Err("URL файла контрольных сумм перенаправлен на недоверенный хост".to_string());
        }
        let csum_text = csum_resp.text().await.map_err(|e| {
            let _ = fs::remove_file(&tmp_path);
            format!("Ошибка чтения checksums.sha256: {e}")
        })?;
        let Some(expected_sha) = parse_checksum_file(&csum_text, &request.asset_name) else {
            let _ = fs::remove_file(&tmp_path);
            return Err(format!(
                "В checksums.sha256 не найдена запись для {}",
                request.asset_name
            ));
        };
        if expected_sha != actual_sha256 {
            let _ = fs::remove_file(&tmp_path);
            return Err(format!(
                "Несовпадение контрольной суммы SHA-256! Ожидалось {expected_sha}, получено {actual_sha256}"
            ));
        }

        emit_progress(
            &app,
            ProgressEvent {
                stage: "extract".to_string(),
                percent: 82.0,
                downloaded_bytes: downloaded,
                total_bytes: total_bytes.max(downloaded),
                speed_bps: 0,
                message: "Распаковка и сохранение пользовательских настроек...".to_string(),
                detail: request.asset_name.clone(),
            },
        );

        let kind = request.asset_kind.to_ascii_lowercase();
        let extract_tmp = tmp_path.clone();
        let extract_dest = install_dir.clone();
        let extract_res = tokio::task::spawn_blocking(move || -> Result<(), String> {
            if kind == "zip" {
                extract_zip_archive(&extract_tmp, &extract_dest)?;
                let _ = fs::remove_file(&extract_tmp);
            } else {
                let exe_target = extract_dest.join("ethernet.exe");
                if exe_target.exists() {
                    let _ = fs::remove_file(&exe_target);
                }
                fs::rename(&extract_tmp, &exe_target)
                    .map_err(|e| format!("Не удалось установить ethernet.exe: {e}"))?;
            }
            Ok(())
        })
        .await
        .map_err(|e| e.to_string())?;

        if let Err(err) = extract_res {
            let _ = fs::remove_file(&tmp_path);
            return Err(err);
        }

        let manifest_path = install_dir.join("release-manifest.json");
        if !manifest_path.exists() {
            let fallback_manifest = serde_json::json!({
                "format": "ethernet-release-v1",
                "version": request.version,
                "channel": request.channel,
                "sha256": actual_sha256,
                "asset": request.asset_name,
            });
            let _ = fs::write(
                &manifest_path,
                serde_json::to_string_pretty(&fallback_manifest).unwrap_or_default(),
            );
        }

        emit_progress(
            &app,
            ProgressEvent {
                stage: "shortcuts".to_string(),
                percent: 94.0,
                downloaded_bytes: downloaded,
                total_bytes: total_bytes.max(downloaded),
                speed_bps: 0,
                message: "Создание ярлыков и регистрация...".to_string(),
                detail: "Windows AppUserModelID".to_string(),
            },
        );

        let exe_path = install_dir.join("ethernet.exe");
        let icon_path = if install_dir.join("ethernet.ico").is_file() {
            install_dir.join("ethernet.ico")
        } else {
            exe_path.clone()
        };

        if request.create_start_menu_shortcut && exe_path.is_file() {
            if let Some(appdata) = std::env::var_os("APPDATA") {
                let lnk = PathBuf::from(appdata)
                    .join("Microsoft")
                    .join("Windows")
                    .join("Start Menu")
                    .join("Programs")
                    .join("Ethernet.lnk");
                let e = exe_path.clone();
                let ic = icon_path.clone();
                let _ = tokio::task::spawn_blocking(move || create_windows_shortcut(&lnk, &e, &ic)).await;
            }
        }

        if request.create_desktop_shortcut && exe_path.is_file() {
            if let Some(home) = std::env::var_os("USERPROFILE") {
                let lnk = PathBuf::from(home).join("Desktop").join("Ethernet.lnk");
                let e = exe_path.clone();
                let ic = icon_path.clone();
                let _ = tokio::task::spawn_blocking(move || create_windows_shortcut(&lnk, &e, &ic)).await;
            }
        }

        let (ver, has_exe) = detect_installed_version(&install_dir);
        cfg.installed_version = ver.or_else(|| Some(request.version.clone()));
        cfg.has_existing_exe = has_exe;
        write_config_to_disk(&cfg)?;

        emit_progress(
            &app,
            ProgressEvent {
                stage: "done".to_string(),
                percent: 100.0,
                downloaded_bytes: downloaded,
                total_bytes: total_bytes.max(downloaded),
                speed_bps: 0,
                message: "Ethernet успешно установлен!".to_string(),
                detail: cfg.install_dir.clone(),
            },
        );

        Ok(cfg)
    }

    #[tauri::command]
    pub fn launch_ethernet(install_dir: String) -> Result<(), String> {
        let dir = PathBuf::from(install_dir.trim());
        validate_install_dir(&dir)?;
        let exe = dir.join("ethernet.exe");
        if !exe.is_file() {
            return Err("Файл ethernet.exe не найден в выбранной папке".to_string());
        }
        std::process::Command::new(&exe)
            .current_dir(&dir)
            .spawn()
            .map_err(|e| format!("Не удалось запустить Ethernet: {e}"))?;
        Ok(())
    }

    #[tauri::command]
    pub fn open_install_dir(install_dir: String) -> Result<(), String> {
        let dir = PathBuf::from(install_dir.trim());
        validate_install_dir(&dir)?;
        if !dir.is_dir() {
            return Err("Папка установки ещё не создана".to_string());
        }
        #[cfg(target_os = "windows")]
        {
            let win_dir = std::env::var_os("SystemRoot")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
            let explorer = win_dir.join("explorer.exe");
            std::process::Command::new(explorer)
                .arg(&dir)
                .spawn()
                .map_err(|e| format!("Не удалось открыть проводник: {e}"))?;
        }
        Ok(())
    }

    #[tauri::command]
    pub fn window_minimize(window: WebviewWindow) -> Result<(), String> {
        window.minimize().map_err(|e| e.to_string())
    }

    #[tauri::command]
    pub fn window_close(window: WebviewWindow) -> Result<(), String> {
        window.close().map_err(|e| e.to_string())
    }

    #[tauri::command]
    pub fn window_start_drag(window: WebviewWindow) -> Result<(), String> {
        window.start_dragging().map_err(|e| e.to_string())
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(
            tauri::plugin::Builder::<tauri::Wry, ()>::new("installer-security")
                .on_navigation(|_, url| is_allowed_installer_navigation(url))
                .build(),
        )
        .invoke_handler(tauri::generate_handler![
            commands::get_installer_config,
            commands::save_installer_config,
            commands::pick_install_dir,
            commands::fetch_releases,
            commands::start_install,
            commands::launch_ethernet,
            commands::open_install_dir,
            commands::window_minimize,
            commands::window_close,
            commands::window_start_drag,
        ])
        .run(tauri::generate_context!())
        .expect("error while running ethernet installer");
}

#[cfg(test)]
mod tests {
    use super::{
        detect_single_top_wrapper, extract_windows_variants, is_allowed_github_download_url,
        parse_checksum_file, sanitize_zip_entry, should_preserve_user_path, validate_install_dir,
        GithubAsset, GithubRelease,
    };
    use std::path::Path;

    #[test]
    fn parse_checksum_file_matches_asset_case_insensitively() {
        let sha = "a".repeat(64);
        let content = format!(
            "# comment\n{sha}  *ethernet-v3.0.0-windows-x64.zip\n{other}  other.zip\n",
            other = "b".repeat(64)
        );
        assert_eq!(
            parse_checksum_file(&content, "Ethernet-v3.0.0-Windows-x64.ZIP"),
            Some(sha)
        );
        assert_eq!(parse_checksum_file(&content, "missing.zip"), None);
    }

    #[test]
    fn sanitize_zip_entry_blocks_traversal_and_strips_single_root() {
        let names = vec![
            "ethernet-v3.0.0/ethernet.exe".to_string(),
            "ethernet-v3.0.0/client/dist/index.html".to_string(),
        ];
        let prefix = detect_single_top_wrapper(&names);
        assert_eq!(prefix.as_deref(), Some("ethernet-v3.0.0/"));

        assert_eq!(
            sanitize_zip_entry("ethernet-v3.0.0\\client\\dist\\index.html", prefix.as_deref()),
            Some(Path::new("client").join("dist").join("index.html"))
        );
        assert_eq!(sanitize_zip_entry("../../evil.dll", None), None);
        assert_eq!(sanitize_zip_entry("C:\\Windows\\system32\\cmd.exe", None), None);
        assert_eq!(sanitize_zip_entry("/etc/passwd", None), None);
    }

    #[test]
    fn should_preserve_user_path_protects_settings_and_custom_assets() {
        let dir = std::env::temp_dir().join("eth_installer_preserve_test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("themes")).unwrap();
        let settings_file = dir.join("ethernet-settings.json");
        let existing_theme = dir.join("themes").join("eth.css");
        std::fs::write(&settings_file, "{}").unwrap();
        std::fs::write(&existing_theme, ":root{}").unwrap();

        assert!(should_preserve_user_path(Path::new("ethernet-settings.json"), &settings_file));
        assert!(should_preserve_user_path(Path::new("themes/eth.css"), &existing_theme));
        assert!(!should_preserve_user_path(
            Path::new("themes/new-default.css"),
            &dir.join("themes").join("new-default.css")
        ));
        assert!(!should_preserve_user_path(
            Path::new("ethernet.exe"),
            &dir.join("ethernet.exe")
        ));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn extract_windows_variants_orders_zip_before_exe_and_skips_non_windows() {
        let releases = vec![GithubRelease {
            tag_name: "v3.0.0".to_string(),
            name: Some("Ethernet v3.0.0".to_string()),
            body: Some("Release notes".to_string()),
            draft: Some(false),
            prerelease: Some(false),
            published_at: Some("2026-11-28T20:00:00Z".to_string()),
            assets: vec![
                GithubAsset {
                    name: "Ethernet-Linux-x64.tar.gz".to_string(),
                    browser_download_url: "https://github.com/a/b.tar.gz".to_string(),
                    size: 100,
                },
                GithubAsset {
                    name: "Ethernet-Windows-x64.exe".to_string(),
                    browser_download_url: "https://github.com/a/b.exe".to_string(),
                    size: 90,
                },
                GithubAsset {
                    name: "ethernet-v3.0.0-windows-x64.zip".to_string(),
                    browser_download_url: "https://github.com/a/b.zip".to_string(),
                    size: 80,
                },
                GithubAsset {
                    name: "ethernet-v3.0.0-windows-x64-lite.zip".to_string(),
                    browser_download_url: "https://github.com/a/lite.zip".to_string(),
                    size: 70,
                },
                GithubAsset {
                    name: "checksums.sha256".to_string(),
                    browser_download_url: "https://github.com/a/checksums.sha256".to_string(),
                    size: 1,
                },
            ],
        }];

        let variants = extract_windows_variants(&releases);
        assert_eq!(variants.len(), 3);
        assert_eq!(variants[0].asset_name, "ethernet-v3.0.0-windows-x64.zip");
        assert_eq!(variants[1].asset_name, "ethernet-v3.0.0-windows-x64-lite.zip");
        assert_eq!(variants[1].label, "Windows x64 (lite)");
        assert_eq!(variants[2].asset_name, "Ethernet-Windows-x64.exe");
        assert_eq!(
            variants[0].checksum_url.as_deref(),
            Some("https://github.com/a/checksums.sha256")
        );
    }

    #[test]
    fn github_download_url_allowlist_blocks_credentials_ports_and_foreign_hosts() {
        assert!(is_allowed_github_download_url(
            "https://github.com/imsosha/ethernet/releases/download/v3.0.0/ethernet.zip"
        ));
        assert!(is_allowed_github_download_url(
            "https://objects.githubusercontent.com/github-production-release-asset/123"
        ));
        assert!(is_allowed_github_download_url(
            "https://release-assets.githubusercontent.com/asset.zip"
        ));
        assert!(!is_allowed_github_download_url("http://github.com/a/b.zip"));
        assert!(!is_allowed_github_download_url("https://github.com:8443/a/b.zip"));
        assert!(!is_allowed_github_download_url("https://user:pass@github.com/a/b.zip"));
        assert!(!is_allowed_github_download_url("https://gist.github.com/evil/a.zip"));
        assert!(!is_allowed_github_download_url("https://evil.example/a.zip"));
    }

    #[test]
    fn validate_install_dir_rejects_unsafe_paths_and_accepts_app_dir() {
        assert!(validate_install_dir(Path::new("")).is_err());
        assert!(validate_install_dir(Path::new("relative\\Ethernet")).is_err());
        assert!(validate_install_dir(Path::new("C:\\")).is_err());
        assert!(validate_install_dir(Path::new("C:\\Users\\..\\Windows\\System32")).is_err());
        assert!(validate_install_dir(Path::new("\\\\server\\share\\Ethernet")).is_err());
        assert!(validate_install_dir(Path::new("C:\\Windows\\Temp")).is_err());
        assert!(validate_install_dir(Path::new("C:\\Users\\wav\\AppData\\Local\\Ethernet")).is_ok());
    }

    #[test]
    fn should_preserve_user_path_protects_local_ai_models() {
        let dir = std::env::temp_dir().join("eth_installer_models_preserve_test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("translations").join("en-ru")).unwrap();
        std::fs::create_dir_all(dir.join("transcriptions").join("whisper-base")).unwrap();
        let tr_file = dir.join("translations").join("en-ru").join("model.bin");
        let wh_file = dir.join("transcriptions").join("whisper-base").join("manifest.json");
        std::fs::write(&tr_file, "bin").unwrap();
        std::fs::write(&wh_file, "{}").unwrap();

        assert!(should_preserve_user_path(
            Path::new("translations/en-ru/model.bin"),
            &tr_file
        ));
        assert!(should_preserve_user_path(
            Path::new("transcriptions/whisper-base/manifest.json"),
            &wh_file
        ));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
