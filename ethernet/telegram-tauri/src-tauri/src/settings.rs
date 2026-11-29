use std::fs;
use std::path::{Path, PathBuf};
use serde_json::Value;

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
        if let Some(root) = resolve_root_from_exe(&exe) {
            return root;
        }
    }
    let cur = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    if let Some(parent) = cur.parent() {
        if parent.join("client").join("package.json").exists()
            && parent.join("telegram-tauri").join("src-tauri").join("Cargo.toml").exists()
        {
            return parent.to_path_buf();
        }
    }
    if cur.join("client").join("package.json").exists() || cur.join("ethernet-settings.json").exists() {
        return cur;
    }
    if let Some(parent) = cur.parent() {
        if parent.join("client").join("package.json").exists() || parent.join("ethernet-settings.json").exists() {
            return parent.to_path_buf();
        }
    }
    cur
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
    let d = get_root_dir().join("client").join("dist");
    if d.exists() {
        d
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
