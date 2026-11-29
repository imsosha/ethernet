use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use serde_json::Value;

static RESOURCE_DIR: OnceLock<PathBuf> = OnceLock::new();

pub fn init_resource_dir(dir: Option<PathBuf>) {
    if let Some(d) = dir {
        let _ = RESOURCE_DIR.set(d);
    }
}

fn is_writable_dir(dir: &Path) -> bool {
    if !dir.is_dir() {
        return false;
    }
    let probe = dir.join(format!(".eth_write_probe_{}", std::process::id()));
    match fs::OpenOptions::new().write(true).create_new(true).open(&probe) {
        Ok(f) => {
            drop(f);
            let _ = fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

fn default_xdg_config_root() -> Option<PathBuf> {
    if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
        let p = PathBuf::from(xdg);
        if !p.as_os_str().is_empty() {
            return Some(p.join("ethernet"));
        }
    }
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|h| !h.as_os_str().is_empty())
        .map(|h| h.join(".config").join("ethernet"))
}

pub fn resolve_root_from_exe(exe: &Path) -> Option<PathBuf> {
    let parent = exe.parent()?;

    // Direct exe at root (e.g. E:\Telegram\ethernet.exe)
    if parent.join("client").join("package.json").exists() || parent.join("ethernet-settings.json").exists() {
        return Some(parent.to_path_buf());
    }

    // Check if exe is in telegram-tauri\src-tauri\target\{debug|release}\ethernet.exe
    if let Some(target) = parent.parent() {
        if let Some(src_tauri) = target.parent() {
            if let Some(super_root) = src_tauri.parent() {
                // Prefer actual workspace root (e.g. E:\Telegram) over stale nested telegram-tauri copies
                if let Some(workspace_root) = super_root.parent() {
                    if workspace_root.join("client").join("package.json").exists()
                        && workspace_root.join("telegram-tauri").join("src-tauri").join("Cargo.toml").exists()
                    {
                        return Some(workspace_root.to_path_buf());
                    }
                }
                if super_root.join("client").join("package.json").exists()
                    || super_root.join("ethernet-settings.json").exists()
                {
                    return Some(super_root.to_path_buf());
                }
            }
            if src_tauri.join("ethernet-settings.json").exists() {
                return Some(src_tauri.to_path_buf());
            }
        }
    }

    None
}

pub fn get_root_dir() -> PathBuf {
    #[cfg(debug_assertions)]
    if let Ok(portable) = std::env::var("PORTABLE_EXECUTABLE_DIR") {
        let p = PathBuf::from(portable);
        if p.exists() {
            return p;
        }
    }
    #[cfg(not(debug_assertions))]
    if let (Ok(portable), Ok(exe)) = (std::env::var("PORTABLE_EXECUTABLE_DIR"), std::env::current_exe()) {
        if let (Ok(p_canon), Some(exe_parent)) = (fs::canonicalize(&portable), exe.parent()) {
            if let Ok(exe_parent_canon) = fs::canonicalize(exe_parent) {
                if p_canon == exe_parent_canon {
                    return p_canon;
                }
            }
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        // Portable layout: files lie next to the binary and the folder is writable.
        if let Some(exe_parent) = exe.parent() {
            let has_portable = exe_parent.join("client").join("dist").join("index.html").exists()
                || exe_parent.join("ethernet-settings.json").exists();
            if has_portable && is_writable_dir(exe_parent) {
                return exe_parent.to_path_buf();
            }
        }
        if let Some(root) = resolve_root_from_exe(&exe) {
            if is_writable_dir(&root) {
                return root;
            }
        }
    }
    // Installed / AppImage layout: user data lives in ~/.config/ethernet
    if let Some(xdg_dir) = default_xdg_config_root() {
        let _ = fs::create_dir_all(&xdg_dir);
        return xdg_dir;
    }
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

/// Folder that contains the read-only bundled assets (client/dist, client/electron, themes).
pub fn get_bundle_assets_dir() -> PathBuf {
    let root = get_root_dir();
    if root.join("client").join("dist").join("index.html").exists() {
        return root;
    }
    if let Some(res) = RESOURCE_DIR.get() {
        if res.join("client").join("dist").join("index.html").exists() {
            return res.clone();
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(exe_parent) = exe.parent() {
            for cand in [
                exe_parent.to_path_buf(),
                exe_parent.join("..").join("lib").join("ethernet"),
                exe_parent.join("..").join("share").join("ethernet"),
            ] {
                if cand.join("client").join("dist").join("index.html").exists() {
                    return cand;
                }
            }
        }
    }
    root
}

pub fn get_electron_asset(name: &str) -> PathBuf {
    let local = get_root_dir().join("client").join("electron").join(name);
    if local.exists() {
        return local;
    }
    get_bundle_assets_dir().join("client").join("electron").join(name)
}

/// Copies built-in themes and default settings into the user data folder on first run.
pub fn seed_defaults_if_missing() {
    let bundle_dir = get_bundle_assets_dir();
    let themes_src = bundle_dir.join("themes");
    if themes_src.is_dir() {
        let themes_dst = get_themes_dir();
        if let Ok(entries) = fs::read_dir(&themes_src) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_file() && p.extension().map_or(false, |e| e == "css") {
                    if let Some(fname) = p.file_name() {
                        let dst_file = themes_dst.join(fname);
                        if !dst_file.exists() {
                            let _ = fs::copy(&p, &dst_file);
                        }
                    }
                }
            }
        }
    }
    let settings_dst = get_settings_path();
    if !settings_dst.exists() {
        let settings_src = bundle_dir.join("ethernet-settings.json");
        if settings_src.is_file() {
            let _ = fs::copy(&settings_src, &settings_dst);
        }
    }
}

pub fn get_settings_path() -> PathBuf {
    get_root_dir().join("ethernet-settings.json")
}

pub fn get_themes_dir() -> PathBuf {
    let d = get_root_dir().join("themes");
    if !d.exists() {
        let _ = fs::create_dir_all(&d);
    }
    d
}

pub fn get_plugins_dir() -> PathBuf {
    let d = get_root_dir().join("plugins");
    if !d.exists() {
        let _ = fs::create_dir_all(&d);
    }
    d
}

pub fn get_wallpapers_dir() -> PathBuf {
    let d = get_root_dir().join("wallpapers");
    if !d.exists() {
        let _ = fs::create_dir_all(&d);
    }
    d
}

pub fn get_translations_dir() -> PathBuf {
    let d = get_root_dir().join("translations");
    if !d.exists() {
        let _ = fs::create_dir_all(&d);
    }
    d
}

pub fn get_transcriptions_dir() -> PathBuf {
    let d = get_root_dir().join("transcriptions");
    if !d.exists() {
        let _ = fs::create_dir_all(&d);
    }
    d
}

pub fn get_dist_dir() -> PathBuf {
    let bundled = get_bundle_assets_dir().join("client").join("dist");
    if bundled.exists() {
        bundled
    } else {
        get_root_dir().join("dist")
    }
}

pub fn read_settings() -> Value {
    let path = get_settings_path();
    if let Ok(content) = fs::read_to_string(&path) {
        if let Ok(mut val) = serde_json::from_str::<Value>(&content) {
            crate::crypto::transform_settings_secrets(&mut val, false);
            return val;
        }
    }
    serde_json::json!({
        "enabledPlugins": [],
        "theme": "default",
        "mod": {},
        "proxySettings": {
            "enabled": false,
            "activeProxyId": null,
            "proxies": []
        }
    })
}

pub fn write_settings(val: &Value) -> Result<(), String> {
    let path = get_settings_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let mut sealed = val.clone();
    crate::crypto::transform_settings_secrets(&mut sealed, true);
    let content = serde_json::to_string_pretty(&sealed).map_err(|e| e.to_string())?;
    fs::write(&path, content).map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_root_prefers_outer_workspace_over_nested_telegram_tauri() {
        let base = std::env::temp_dir().join("eth_root_res_test");
        let _ = fs::remove_dir_all(&base);
        let nested = base.join("telegram-tauri");
        let release_dir = nested.join("src-tauri").join("target").join("release");

        fs::create_dir_all(base.join("client")).unwrap();
        fs::write(base.join("client").join("package.json"), "{}").unwrap();
        fs::create_dir_all(nested.join("client")).unwrap();
        fs::write(nested.join("client").join("package.json"), "{}").unwrap();
        fs::write(nested.join("ethernet-settings.json"), "{}").unwrap();
        fs::create_dir_all(&release_dir).unwrap();
        fs::write(nested.join("src-tauri").join("Cargo.toml"), "[package]").unwrap();

        let target_exe = release_dir.join("ethernet.exe");
        let root_exe = base.join("ethernet.exe");
        let expected = fs::canonicalize(&base).unwrap();

        assert_eq!(
            fs::canonicalize(resolve_root_from_exe(&target_exe).unwrap()).unwrap(),
            expected
        );
        assert_eq!(
            fs::canonicalize(resolve_root_from_exe(&root_exe).unwrap()).unwrap(),
            expected
        );

        let _ = fs::remove_dir_all(&base);
    }
}
