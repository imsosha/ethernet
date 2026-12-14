use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use tauri::{Emitter, WebviewWindow};
use serde_json::Value;
use crate::{security, settings};

const MAX_TEXT_FILE_BYTES: usize = 20 * 1024 * 1024;
const MAX_WALLPAPER_BYTES: usize = 50 * 1024 * 1024;

static APPROVED_WALLPAPER_PICKS: OnceLock<Mutex<Vec<PathBuf>>> = OnceLock::new();
static PROXY_PING_TIMES: OnceLock<Mutex<std::collections::VecDeque<Instant>>> = OnceLock::new();

fn register_approved_wallpaper_pick(path: &Path) {
    if let Ok(canon) = fs::canonicalize(path) {
        let store = APPROVED_WALLPAPER_PICKS.get_or_init(|| Mutex::new(Vec::new()));
        if let Ok(mut guard) = store.lock() {
            guard.retain(|p| p != &canon);
            guard.push(canon);
            if guard.len() > 16 {
                let excess = guard.len() - 16;
                guard.drain(0..excess);
            }
        }
    }
}

fn is_approved_wallpaper_source(canon_path: &Path) -> bool {
    if let Ok(wp_canon) = fs::canonicalize(settings::get_wallpapers_dir()) {
        if canon_path.starts_with(&wp_canon) {
            return true;
        }
    }
    let store = APPROVED_WALLPAPER_PICKS.get_or_init(|| Mutex::new(Vec::new()));
    store
        .lock()
        .map(|guard| guard.iter().any(|p| p == canon_path))
        .unwrap_or(false)
}

fn sanitize_wallpaper_metadata(wp: &Value) -> Option<Value> {
    if wp.is_null() {
        return None;
    }
    let file_raw = wp.get("file").and_then(|f| f.as_str())?.trim();
    if file_raw.is_empty() {
        return None;
    }
    let lower = file_raw.to_ascii_lowercase();
    if security::is_valid_css_color(file_raw) {
        return Some(serde_json::json!({
            "slug": "color",
            "file": file_raw,
            "kind": "color"
        }));
    }
    if lower.starts_with("data:") {
        if is_safe_wallpaper_data_uri(file_raw) {
            let kind = if lower.starts_with("data:video/") { "video" } else { "image" };
            return Some(serde_json::json!({
                "slug": "custom-bg",
                "file": file_raw,
                "kind": kind
            }));
        }
        return None;
    }
    let stripped = file_raw
        .strip_prefix("/ethernet/wallpapers/")
        .or_else(|| file_raw.strip_prefix("/hermes/wallpapers/"))
        .unwrap_or(file_raw);
    if let Ok(clean_name) = security::sanitize_single_name(stripped, &[]) {
        if is_allowed_wallpaper_ext(&clean_name) {
            let is_vid = clean_name.to_ascii_lowercase().ends_with(".mp4")
                || clean_name.to_ascii_lowercase().ends_with(".webm");
            return Some(serde_json::json!({
                "slug": wp.get("slug").and_then(|s| s.as_str()).unwrap_or("custom-bg"),
                "file": clean_name,
                "kind": if is_vid { "video" } else { "image" }
            }));
        }
    }
    None
}

fn require_main_window(window: &WebviewWindow) -> Result<(), String> {
    if window.label() != "main" {
        return Err("Forbidden: command requires main window".to_string());
    }
    Ok(())
}

fn prepare_save_file_params(
    default_name: &str,
    ext: &str,
    content_len: usize,
) -> Result<(String, String), String> {
    if content_len > MAX_TEXT_FILE_BYTES {
        return Err("Export content exceeds 20 MiB limit".to_string());
    }
    let normalized_ext = ext.trim().trim_start_matches('.').to_ascii_lowercase();
    if !security::is_allowed_save_file_ext(&normalized_ext) {
        return Err("Disallowed export file extension".to_string());
    }
    let mut safe_name = security::sanitize_download_filename(default_name);
    let expected_suffix = format!(".{}", normalized_ext);
    if !safe_name.to_ascii_lowercase().ends_with(&expected_suffix) {
        safe_name.push_str(&expected_suffix);
    }
    Ok((safe_name, normalized_ext))
}

fn extract_css_theme_tag(content: &str, tag: &str) -> Option<String> {
    let needle = format!("@{}", tag);
    for line in content.lines().take(24) {
        if let Some(pos) = line.find(&needle) {
            let after = &line[pos + needle.len()..];
            if after.chars().next().map_or(false, |c| !c.is_whitespace()) {
                continue;
            }
            let cleaned = after
                .trim()
                .trim_end_matches("*/")
                .trim();
            if !cleaned.is_empty() {
                return Some(cleaned.to_string());
            }
        }
    }
    None
}

// --- Темы ---

#[tauri::command]
pub fn themes_list(window: WebviewWindow) -> Result<Vec<Value>, String> {
    require_main_window(&window)?;
    let themes_dir = settings::get_themes_dir();
    let s = settings::read_settings();
    let active_theme = s.get("theme").and_then(|t| t.as_str()).unwrap_or("");
    let all_plugins = crate::plugins::list_plugins(false);

    let mut list = Vec::new();
    if let Ok(entries) = fs::read_dir(&themes_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if !p.is_file() {
                continue;
            }
            let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("");
            if ext == "css" || ext == "json" || ext == "eth" || ext == "eth-theme" {
                let name = p.file_stem().and_then(|s| s.to_str()).unwrap_or("").to_string();
                let is_active = !active_theme.is_empty() && name.eq_ignore_ascii_case(&active_theme);

                let mut display_name = name.clone();
                let mut description = String::new();
                let mut author = String::new();
                let mut version = String::new();
                let mut icon = String::new();

                if let Ok(raw) = fs::read_to_string(&p) {
                    if ext == "css" {
                        if let Some(v) = extract_css_theme_tag(&raw, "name") {
                            display_name = v;
                        }
                        if let Some(v) = extract_css_theme_tag(&raw, "description") {
                            description = v;
                        }
                        if let Some(v) = extract_css_theme_tag(&raw, "author") {
                            author = v;
                        }
                        if let Some(v) = extract_css_theme_tag(&raw, "version") {
                            version = v;
                        }
                        if let Some(v) = extract_css_theme_tag(&raw, "icon") {
                            icon = v;
                        }
                    } else if let Ok(parsed) = serde_json::from_str::<Value>(&raw) {
                        if let Some(v) = parsed.get("name").and_then(Value::as_str).filter(|s| !s.is_empty()) {
                            display_name = v.to_string();
                        }
                        if let Some(v) = parsed.get("description").and_then(Value::as_str) {
                            description = v.to_string();
                        }
                        if let Some(v) = parsed.get("author").and_then(Value::as_str) {
                            author = v.to_string();
                        }
                        if let Some(v) = parsed.get("version").and_then(Value::as_str) {
                            version = v.to_string();
                        }
                        if let Some(v) = parsed.get("icon").and_then(Value::as_str) {
                            icon = v.to_string();
                        }
                    }
                }

                let plugins_count = all_plugins
                    .iter()
                    .filter(|pl| {
                        pl.get("themeDependency")
                            .or_else(|| pl.get("requiredForTheme"))
                            .and_then(|d| d.as_str())
                            .map_or(false, |d| {
                                crate::plugins::theme_dep_matches(d, &name)
                                    || crate::plugins::theme_dep_matches(d, &display_name)
                            })
                    })
                    .count();
                let mut item = serde_json::json!({
                    "name": name,
                    "rawName": name,
                    "displayName": display_name,
                    "active": is_active,
                    "filename": entry.file_name().to_string_lossy(),
                    "hasPlugins": plugins_count > 0,
                    "pluginsCount": plugins_count
                });
                if let Some(obj) = item.as_object_mut() {
                    if !description.is_empty() {
                        obj.insert("description".to_string(), Value::String(description));
                    }
                    if !author.is_empty() {
                        obj.insert("author".to_string(), Value::String(author));
                    }
                    if !version.is_empty() {
                        obj.insert("version".to_string(), Value::String(version));
                    }
                    if !icon.is_empty() {
                        obj.insert("icon".to_string(), Value::String(icon));
                    }
                }
                list.push(item);
            }
        }
    }
    Ok(list)
}

#[tauri::command]
pub fn theme_read(window: WebviewWindow, name: String) -> Result<String, String> {
    require_main_window(&window)?;
    let themes_dir = settings::get_themes_dir();
    let clean = security::sanitize_single_name(&name, &[".css", ".json", ".eth", ".eth-theme"])?;
    let candidates = [
        format!("{}.css", clean),
        format!("{}.json", clean),
        format!("{}.eth", clean),
        format!("{}.eth-theme", clean),
    ];
    for cname in &candidates {
        if let Some(target) = security::resolve_contained_path(&themes_dir, cname) {
            if target.exists() && target.is_file() {
                return fs::read_to_string(&target).map_err(|e| e.to_string());
            }
        }
    }
    Err("Theme not found".to_string())
}

#[tauri::command]
pub fn theme_save(
    window: WebviewWindow,
    name: String,
    css: String,
    wallpaper_info: Option<Value>,
) -> Result<String, String> {
    require_main_window(&window)?;
    if css.len() > MAX_TEXT_FILE_BYTES {
        return Err("Theme CSS exceeds 20 MiB limit".to_string());
    }
    let themes_dir = settings::get_themes_dir();
    let safe_name = security::sanitize_single_name(&name, &[".css", ".json", ".eth", ".eth-theme"])
        .unwrap_or_else(|_| "Тема".to_string());
    let target = security::resolve_contained_path(&themes_dir, &format!("{}.css", safe_name))
        .ok_or_else(|| "Invalid theme path".to_string())?;
    fs::write(&target, &css).map_err(|e| e.to_string())?;

    // Если есть устаревшие .json или .eth с тем же именем, удаляем их чтобы не дублировать тему
    for ext in &["json", "eth", "eth-theme"] {
        if let Some(old) = security::resolve_contained_path(&themes_dir, &format!("{}.{}", safe_name, ext)) {
            if old.exists() && old != target {
                let _ = fs::remove_file(old);
            }
        }
    }

    let mut s = settings::read_settings();
    if let Some(obj) = s.as_object_mut() {
        if let Some(raw_wp) = wallpaper_info {
            if let Some(wp) = sanitize_wallpaper_metadata(&raw_wp) {
                let mut theme_wps = obj.get("themeWallpapers")
                    .and_then(|v| v.as_object())
                    .cloned()
                    .unwrap_or_default();
                theme_wps.insert(safe_name.clone(), wp.clone());
                obj.insert("themeWallpapers".to_string(), Value::Object(theme_wps));
                obj.insert("wallpaper".to_string(), wp);
            }
        }
        obj.insert("theme".to_string(), serde_json::json!(safe_name));
        let _ = settings::write_settings(&s);
    }
    Ok(safe_name)
}

#[tauri::command]
pub fn theme_delete(window: WebviewWindow, name: String) -> Result<bool, String> {
    require_main_window(&window)?;
    let clean_name = security::sanitize_single_name(&name, &[".eth-theme", ".css", ".json", ".eth"])?;
    let themes_dir = settings::get_themes_dir();
    let candidate_names = [
        format!("{}.css", clean_name),
        format!("{}.json", clean_name),
        format!("{}.eth", clean_name),
        format!("{}.eth-theme", clean_name),
    ];
    let mut deleted = false;
    for cname in &candidate_names {
        if let Some(c) = security::resolve_contained_path(&themes_dir, cname) {
            if c.exists() && c.is_file() {
                if fs::remove_file(&c).is_ok() {
                    deleted = true;
                }
            }
        }
    }
    let mut s = settings::read_settings();
    if let Some(obj) = s.as_object_mut() {
        let was_active = obj
            .get("theme")
            .and_then(|v| v.as_str())
            .map(|t| t.eq_ignore_ascii_case(&clean_name))
            .unwrap_or(false);
        if was_active {
            obj.remove("theme");
            obj.insert("wallpaper".to_string(), serde_json::Value::Null);
            if let Some(m) = obj.get_mut("mod").and_then(|m| m.as_object_mut()) {
                m.insert("colors".to_string(), serde_json::json!({}));
                m.remove("wallpaperFile");
                m.remove("wallpaperKind");
                m.remove("wallpaperOriginalPath");
            }
        }
        if let Some(tw) = obj.get_mut("themeWallpapers").and_then(|v| v.as_object_mut()) {
            let matching_keys: Vec<String> = tw
                .keys()
                .filter(|k| k.eq_ignore_ascii_case(&clean_name))
                .cloned()
                .collect();
            for k in matching_keys {
                tw.remove(&k);
            }
        }
        let _ = settings::write_settings(&s);
    }
    Ok(deleted)
}

#[tauri::command]
pub fn theme_activate(window: WebviewWindow, name: Option<String>) -> Result<bool, String> {
    require_main_window(&window)?;
    let mut s = settings::read_settings();
    if let Some(obj) = s.as_object_mut() {
        let prev_theme = obj
            .get("theme")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .filter(|s| !s.is_empty() && s != "default");
        if let Some(n) = name {
            let raw_trimmed = n.trim();
            let clean_name_owned = if raw_trimmed.is_empty() || raw_trimmed.eq_ignore_ascii_case("default") {
                "default".to_string()
            } else {
                security::sanitize_single_name(raw_trimmed, &[".css", ".json", ".eth", ".eth-theme"])?
            };
            let clean_name = clean_name_owned.as_str();

            if clean_name == "default" || clean_name.is_empty() {
                obj.remove("theme");
                obj.insert("wallpaper".to_string(), serde_json::Value::Null);
                if let Some(m) = obj.get_mut("mod").and_then(|m| m.as_object_mut()) {
                    m.insert("colors".to_string(), serde_json::json!({}));
                    m.remove("wallpaperFile");
                    m.remove("wallpaperKind");
                    m.remove("wallpaperOriginalPath");
                }
                crate::plugins::sync_theme_plugins(obj, prev_theme.as_deref(), None);
            } else {
                obj.insert("theme".to_string(), serde_json::json!(clean_name));
                crate::plugins::sync_theme_plugins(obj, prev_theme.as_deref(), Some(clean_name));
                // 1. Сначала проверяем явную привязку / сброс обоев для этой темы в themeWallpapers
                let mut found_wallpaper: Option<serde_json::Value> = None;
                let mut explicitly_cleared = false;
                if let Some(theme_wps) = obj.get("themeWallpapers").and_then(|v| v.as_object()) {
                    if let Some(saved_wp) = theme_wps.get(clean_name) {
                        let is_cleared = saved_wp.is_null()
                            || saved_wp.get("cleared").and_then(|c| c.as_bool()).unwrap_or(false)
                            || saved_wp.get("file").map_or(true, |f| f.is_null() || f.as_str().map_or(false, |s| s.trim().is_empty()));
                        if is_cleared {
                            explicitly_cleared = true;
                        } else {
                            found_wallpaper = Some(saved_wp.clone());
                        }
                    }
                }

                let themes_dir = settings::get_themes_dir();
                let candidate_names = [
                    format!("{}.json", clean_name),
                    format!("{}.eth", clean_name),
                    format!("{}.css", clean_name),
                    format!("{}.eth-theme", clean_name),
                ];
                for cname in &candidate_names {
                    let Some(cand) = security::resolve_contained_path(&themes_dir, cname) else {
                        continue;
                    };
                    if cand.exists() && cand.is_file() {
                        if let Ok(content) = fs::read_to_string(&cand) {
                            if cand.extension().map_or(false, |e| e == "json" || e == "eth") {
                                if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&content) {
                                    if !explicitly_cleared && found_wallpaper.is_none() {
                                        if let Some(wp) = parsed.get("wallpaper") {
                                            if let Some(safe_wp) = sanitize_wallpaper_metadata(wp) {
                                                found_wallpaper = Some(safe_wp);
                                            }
                                        }
                                    }
                                    if let Some(m) = parsed.get("mod") {
                                        obj.insert("mod".to_string(), m.clone());
                                    }
                                }
                                break;
                            } else {
                                if !explicitly_cleared && found_wallpaper.is_none() {
                                    // Extract wallpaper
                                    if let Some(start) = content.find("@wallpaper") {
                                        let rest = &content[start + 10..];
                                        let comment_end = rest.find("*/").unwrap_or(rest.len());
                                        let candidate = &rest[..comment_end];
                                        if let Some(brace_start) = candidate.find('{') {
                                            if let Some(brace_end) = candidate.rfind('}') {
                                                let json_slice = &candidate[brace_start..=brace_end];
                                                if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(json_slice) {
                                                    if let Some(safe_wp) = sanitize_wallpaper_metadata(&parsed) {
                                                        found_wallpaper = Some(safe_wp);
                                                    }
                                                }
                                            }
                                        }
                                    }
                                    if found_wallpaper.is_none() {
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
                                                    if let Some(safe_wp) = sanitize_wallpaper_metadata(&cand_wp) {
                                                        found_wallpaper = Some(safe_wp);
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                                // Extract @mod metadata JSON if present
                                let mut parsed_mod_obj: Option<serde_json::Map<String, Value>> = None;
                                if let Some(mod_start) = content.find("@mod") {
                                    let rest = &content[mod_start + 4..];
                                    let comment_end = rest.find("*/").unwrap_or(rest.len());
                                    let candidate = &rest[..comment_end];
                                    if let Some(brace_start) = candidate.find('{') {
                                        if let Some(brace_end) = candidate.rfind('}') {
                                            let json_slice = &candidate[brace_start..=brace_end];
                                            if let Ok(Value::Object(m)) = serde_json::from_str::<Value>(json_slice) {
                                                parsed_mod_obj = Some(m);
                                            }
                                        }
                                    }
                                }
                                // Extract colors & mod
                                let mut colors = serde_json::Map::new();
                                for line in content.lines() {
                                    let trimmed = line.trim();
                                    if trimmed.starts_with("--color-") {
                                        if let Some((k, v)) = trimmed.split_once(':') {
                                            let clean_k = k.trim();
                                            let clean_v = v.trim_end_matches(';').replace("!important", "").trim().to_string();
                                            if !clean_v.is_empty() {
                                                colors.insert(clean_k.to_string(), serde_json::json!(clean_v));
                                            }
                                        }
                                    }
                                }
                                let has_parsed_mod = parsed_mod_obj.is_some();
                                let mut mod_obj = parsed_mod_obj.unwrap_or_else(|| {
                                    obj.get("mod").and_then(|m| m.as_object()).cloned().unwrap_or_default()
                                });
                                if !colors.is_empty() || !mod_obj.contains_key("colors") {
                                    mod_obj.insert("colors".to_string(), serde_json::Value::Object(colors));
                                } else if !has_parsed_mod {
                                    mod_obj.insert("colors".to_string(), serde_json::json!({}));
                                }
                                obj.insert("mod".to_string(), serde_json::Value::Object(mod_obj));
                                break;
                            }
                        }
                    }
                }
                if let Some(wp) = found_wallpaper {
                    obj.insert("wallpaper".to_string(), wp.clone());
                    let mut theme_wps = obj.get("themeWallpapers").and_then(|v| v.as_object()).cloned().unwrap_or_default();
                    theme_wps.insert(clean_name.to_string(), wp.clone());
                    obj.insert("themeWallpapers".to_string(), Value::Object(theme_wps));
                    if let Some(m) = obj.get_mut("mod").and_then(|m| m.as_object_mut()) {
                        if let Some(f) = wp.get("file").and_then(|f| f.as_str()) {
                            m.insert("wallpaperFile".to_string(), serde_json::json!(f));
                        }
                        if let Some(k) = wp.get("kind").and_then(|k| k.as_str()) {
                            m.insert("wallpaperKind".to_string(), serde_json::json!(k));
                        }
                    }
                } else {
                    obj.insert("wallpaper".to_string(), serde_json::Value::Null);
                    if let Some(m) = obj.get_mut("mod").and_then(|m| m.as_object_mut()) {
                        m.remove("wallpaperFile");
                        m.remove("wallpaperKind");
                        m.remove("wallpaperOriginalPath");
                    }
                }
            }
        } else {
            obj.remove("theme");
            obj.insert("wallpaper".to_string(), serde_json::Value::Null);
            if let Some(m) = obj.get_mut("mod").and_then(|m| m.as_object_mut()) {
                m.insert("colors".to_string(), serde_json::json!({}));
                m.remove("wallpaperFile");
                m.remove("wallpaperKind");
                m.remove("wallpaperOriginalPath");
            }
            crate::plugins::sync_theme_plugins(obj, prev_theme.as_deref(), None);
        }
        settings::write_settings(&s)?;
        return Ok(true);
    }
    Err("Failed to update settings".to_string())
}

// --- Плагины ---

#[tauri::command]
pub fn plugins_list(window: WebviewWindow) -> Result<Vec<Value>, String> {
    require_main_window(&window)?;
    Ok(crate::plugins::list_plugins(false))
}

#[tauri::command]
pub fn plugin_read(window: WebviewWindow, id: String) -> Result<Value, String> {
    require_main_window(&window)?;
    if !crate::plugins::is_valid_plugin_id(&id) {
        return Err("Invalid plugin id".to_string());
    }
    let p_dir = security::resolve_contained_path(&settings::get_plugins_dir(), &id)
        .ok_or_else(|| "Invalid plugin path".to_string())?;
    let manifest_path = p_dir.join("manifest.json");
    let code_path = p_dir.join("index.js");

    let manifest = fs::read_to_string(&manifest_path).unwrap_or_default();
    let code = fs::read_to_string(&code_path).unwrap_or_default();
    let manifest_str = if manifest.trim().is_empty() {
        "{}".to_string()
    } else {
        manifest
    };

    Ok(serde_json::json!({
        "id": id,
        "manifest": manifest_str,
        "code": code
    }))
}

#[tauri::command]
pub fn plugin_save(window: WebviewWindow, plugin: Value) -> Result<String, String> {
    require_main_window(&window)?;
    crate::plugins::save_plugin(&plugin)
}

#[tauri::command]
pub fn plugin_delete(window: WebviewWindow, id: String) -> Result<bool, String> {
    require_main_window(&window)?;
    crate::plugins::delete_plugin(&id)
}

#[tauri::command]
pub fn plugin_toggle(window: WebviewWindow, id: String) -> Result<bool, String> {
    require_main_window(&window)?;
    if !crate::plugins::is_valid_plugin_id(&id) {
        return Err("Invalid plugin id".to_string());
    }
    let mut s = settings::read_settings();
    let mut enabled_plugins: Vec<String> = s.get("enabledPlugins")
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter().filter_map(|x| x.as_str()).map(|s| s.to_string()).collect())
        .unwrap_or_default();

    let new_state;
    if enabled_plugins.contains(&id) {
        enabled_plugins.retain(|x| x != &id);
        new_state = false;
    } else {
        enabled_plugins.push(id);
        new_state = true;
    }

    if let Some(obj) = s.as_object_mut() {
        obj.insert("enabledPlugins".to_string(), serde_json::json!(enabled_plugins));
        settings::write_settings(&s)?;
    }
    Ok(new_state)
}

#[tauri::command]
pub fn plugin_set_permission(
    window: WebviewWindow,
    id: String,
    permission: String,
    granted: bool,
) -> Result<bool, String> {
    require_main_window(&window)?;
    if !crate::plugins::is_valid_plugin_id(&id) {
        return Err("Invalid plugin id".to_string());
    }
    let mut s = settings::read_settings();
    if let Some(obj) = s.as_object_mut() {
        let perms = obj.entry("pluginPermissions".to_string())
            .or_insert_with(|| serde_json::json!({}));
        if let Some(p_obj) = perms.as_object_mut() {
            let plugin_p = p_obj.entry(id).or_insert_with(|| serde_json::json!({}));
            if let Some(sub) = plugin_p.as_object_mut() {
                sub.insert(permission, serde_json::json!(granted));
            }
        }
        settings::write_settings(&s)?;
    }
    Ok(true)
}

#[tauri::command]
pub fn plugin_inspect(window: WebviewWindow, payload: Value) -> Result<Value, String> {
    require_main_window(&window)?;
    Ok(crate::plugins::inspect_plugin_payload(&payload))
}

// --- Мод настройки ---

#[tauri::command]
pub fn mod_get(window: WebviewWindow) -> Result<Value, String> {
    require_main_window(&window)?;
    let s = settings::read_settings();
    Ok(s.get("mod").cloned().unwrap_or(serde_json::json!({})))
}

#[tauri::command]
pub fn mod_set(window: WebviewWindow, r#mod: Option<Value>, mod_val: Option<Value>) -> Result<bool, String> {
    require_main_window(&window)?;
    let mut mod_val = mod_val.or(r#mod).unwrap_or_else(|| serde_json::json!({}));
    if let Some(inner) = mod_val.get("mod").cloned() {
        mod_val = inner;
    }
    let mut s = settings::read_settings();
    if let Some(obj) = s.as_object_mut() {
        if let Some(wp_file) = mod_val.get("wallpaperFile").and_then(|v| v.as_str()) {
            if !wp_file.is_empty() {
                let kind = mod_val.get("wallpaperKind").and_then(|v| v.as_str()).unwrap_or("image");
                let cand_wp = serde_json::json!({
                    "file": wp_file,
                    "kind": kind
                });
                if let Some(safe_wp) = sanitize_wallpaper_metadata(&cand_wp) {
                    obj.insert("wallpaper".to_string(), safe_wp);
                } else if let Some(m) = mod_val.as_object_mut() {
                    m.remove("wallpaperFile");
                    m.remove("wallpaperKind");
                }
            } else {
                obj.insert("wallpaper".to_string(), serde_json::Value::Null);
            }
        }
        obj.insert("mod".to_string(), mod_val);
        settings::write_settings(&s)?;
        return Ok(true);
    }
    Err("Failed to save mod settings".to_string())
}

// --- Обои ---

pub(crate) fn is_allowed_wallpaper_ext(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    [".png", ".jpg", ".jpeg", ".webp", ".gif", ".svg", ".mp4", ".webm"]
        .iter()
        .any(|ext| lower.ends_with(ext))
}

pub(crate) fn is_safe_wallpaper_data_uri(uri: &str) -> bool {
    let trimmed = uri.trim();
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("data:image/svg+xml") {
        let Some(comma_idx) = trimmed.find(',') else {
            return false;
        };
        let meta = &lower[..comma_idx];
        let body = trimmed[comma_idx + 1..].trim();
        let decoded_str = if meta.contains(";base64") {
            use base64::Engine;
            let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(body) else {
                return false;
            };
            String::from_utf8_lossy(&bytes).into_owned()
        } else {
            decode_percent(body)
        };
        return security::is_safe_svg_text(&decoded_str);
    }
    [
        "data:image/png;",
        "data:image/jpeg;",
        "data:image/jpg;",
        "data:image/webp;",
        "data:image/gif;",
        "data:video/mp4;",
        "data:video/webm;",
    ]
    .iter()
    .any(|prefix| lower.starts_with(prefix))
}

fn validate_and_decode_wallpaper_b64(raw_b64: &str, ext: &str) -> Result<Vec<u8>, String> {
    use base64::Engine;
    let content_b64 = if let Some(idx) = raw_b64.find(";base64,") {
        &raw_b64[idx + 8..]
    } else {
        raw_b64
    };
    if content_b64.len() > 70 * 1024 * 1024 {
        return Err("Wallpaper file is too large".to_string());
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(content_b64.trim())
        .map_err(|e| e.to_string())?;
    if bytes.len() > MAX_WALLPAPER_BYTES {
        return Err("Wallpaper file exceeds 50 MiB limit".to_string());
    }
    if !security::validate_wallpaper_bytes(&bytes, ext) {
        return Err("Wallpaper file signature or SVG content failed validation".to_string());
    }
    Ok(bytes)
}

#[tauri::command]
pub fn wallpaper_set_file(window: WebviewWindow, payload: Value) -> Result<Value, String> {
    require_main_window(&window)?;
    let payload = if let Some(inner) = payload.get("payload") {
        inner
    } else {
        &payload
    };
    let current_theme = payload.get("themeName")
        .and_then(|v| v.as_str())
        .and_then(|s| security::sanitize_single_name(s, &[".css", ".json", ".eth", ".eth-theme"]).ok())
        .unwrap_or_else(|| {
            let s = settings::read_settings();
            s.get("theme").and_then(|t| t.as_str()).unwrap_or("default").to_string()
        });

    let kind = payload.get("kind").and_then(|v| v.as_str()).unwrap_or("");
    let file_val = payload.get("file").or_else(|| payload.get("path")).or_else(|| payload.get("originalPath")).and_then(|v| v.as_str());

    if kind == "color" || file_val.map_or(false, |f| f.starts_with('#') || f.starts_with("rgb") || f.starts_with("hsl")) {
        let color_val = file_val.unwrap_or("#16171a").trim();
        if !security::is_valid_css_color(color_val) {
            return Err("Invalid wallpaper CSS color".to_string());
        }
        let wp_info = serde_json::json!({
            "slug": "color",
            "file": color_val,
            "kind": "color",
            "originalPath": color_val
        });
        let mut s = settings::read_settings();
        if let Some(obj) = s.as_object_mut() {
            let mut theme_wps = obj.get("themeWallpapers").and_then(|v| v.as_object()).cloned().unwrap_or_default();
            theme_wps.insert(current_theme, wp_info.clone());
            obj.insert("themeWallpapers".to_string(), Value::Object(theme_wps));
            obj.insert("wallpaper".to_string(), wp_info.clone());
            if let Some(m) = obj.get_mut("mod").and_then(|m| m.as_object_mut()) {
                m.insert("wallpaperFile".to_string(), serde_json::json!(color_val));
                m.insert("wallpaperKind".to_string(), serde_json::json!("color"));
            }
            let _ = settings::write_settings(&s);
        }
        return Ok(wp_info);
    }

    // Check if file_val is a data: URI (e.g. SVG or image/video)
    if let Some(f) = file_val {
        if f.trim_start().to_ascii_lowercase().starts_with("data:") {
            if !is_safe_wallpaper_data_uri(f) {
                return Err("Unsupported or unsafe data URI for wallpaper".to_string());
            }
            let is_vid = f.trim_start().to_ascii_lowercase().starts_with("data:video/");
            let wp_info = serde_json::json!({
                "slug": "custom-data-bg",
                "file": f,
                "kind": if is_vid { "video" } else { "image" },
                "originalPath": f
            });
            let mut s = settings::read_settings();
            if let Some(obj) = s.as_object_mut() {
                let mut theme_wps = obj.get("themeWallpapers").and_then(|v| v.as_object()).cloned().unwrap_or_default();
                theme_wps.insert(current_theme, wp_info.clone());
                obj.insert("themeWallpapers".to_string(), Value::Object(theme_wps));
                obj.insert("wallpaper".to_string(), wp_info.clone());
                if let Some(m) = obj.get_mut("mod").and_then(|m| m.as_object_mut()) {
                    m.insert("wallpaperFile".to_string(), serde_json::json!(f));
                    m.insert("wallpaperKind".to_string(), serde_json::json!(if is_vid { "video" } else { "image" }));
                }
                let _ = settings::write_settings(&s);
            }
            return Ok(wp_info);
        }
    }

    let src_path = payload.get("path").or_else(|| payload.get("originalPath")).and_then(|v| v.as_str());
    let filename_opt = payload.get("name").or_else(|| payload.get("file")).and_then(|v| v.as_str());

    let wallpapers_dir = settings::get_wallpapers_dir();

    let (saved_filename, is_video) = if let Some(src) = src_path {
        let p = Path::new(src);
        let p_canon = fs::canonicalize(p).map_err(|_| "Source wallpaper file not found".to_string())?;
        if !p_canon.is_file() {
            return Err("Source wallpaper path is not a regular file".to_string());
        }
        if !is_approved_wallpaper_source(&p_canon) {
            return Err("Wallpaper file must be selected via the system file picker".to_string());
        }
        let src_ext = p_canon
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if !is_allowed_wallpaper_ext(&format!(".{}", src_ext)) {
            return Err("Unsupported source wallpaper file extension".to_string());
        }
        let meta = fs::metadata(&p_canon).map_err(|e| e.to_string())?;
        if meta.len() > MAX_WALLPAPER_BYTES as u64 {
            return Err("Wallpaper file exceeds 50 MiB limit".to_string());
        }
        let bytes = fs::read(&p_canon).map_err(|e| e.to_string())?;
        if !security::validate_wallpaper_bytes(&bytes, &src_ext) {
            return Err("Wallpaper file contents do not match its declared media format".to_string());
        }

        let raw_fname = filename_opt.unwrap_or_else(|| p_canon.file_name().and_then(|f| f.to_str()).unwrap_or("wallpaper.jpg"));
        let mut fname = security::sanitize_single_name(raw_fname, &[])?;
        let expected_suffix = format!(".{}", src_ext);
        if !fname.to_ascii_lowercase().ends_with(&expected_suffix) {
            fname = format!("{}{}", fname.trim_end_matches('.'), expected_suffix);
        }
        let dest = security::resolve_contained_path(&wallpapers_dir, &fname)
            .ok_or_else(|| "Invalid destination wallpaper path".to_string())?;
        if p_canon != dest {
            fs::write(&dest, &bytes).map_err(|e| e.to_string())?;
        }
        let is_vid = src_ext == "mp4" || src_ext == "webm";
        (fname, is_vid)
    } else if let Some(raw_fname) = file_val {
        let fname = security::sanitize_single_name(raw_fname, &[])?;
        if !is_allowed_wallpaper_ext(&fname) {
            return Err("Unsupported wallpaper file extension".to_string());
        }
        let dest = security::resolve_contained_path(&wallpapers_dir, &fname)
            .ok_or_else(|| "Invalid wallpaper filename".to_string())?;
        if dest.exists() && dest.is_file() {
            let lower_fname = fname.to_ascii_lowercase();
            let is_vid = lower_fname.ends_with(".mp4") || lower_fname.ends_with(".webm");
            (fname, is_vid)
        } else if let Some(b64) = payload.get("content").or_else(|| payload.get("base64")).and_then(|v| v.as_str()) {
            let ext = fname.rsplit_once('.').map(|(_, e)| e).unwrap_or("");
            let bytes = validate_and_decode_wallpaper_b64(b64, ext)?;
            fs::write(&dest, bytes).map_err(|e| e.to_string())?;
            let lower_fname = fname.to_ascii_lowercase();
            let is_vid = lower_fname.ends_with(".mp4") || lower_fname.ends_with(".webm");
            (fname, is_vid)
        } else {
            return Err("Wallpaper file not found".to_string());
        }
    } else if let Some(raw_b64) = payload.get("content").or_else(|| payload.get("base64")).and_then(|v| v.as_str()) {
        let raw_fname = filename_opt.unwrap_or("wallpaper.jpg");
        let fname = security::sanitize_single_name(raw_fname, &[])?;
        if !is_allowed_wallpaper_ext(&fname) {
            return Err("Unsupported wallpaper file extension".to_string());
        }
        let ext = fname.rsplit_once('.').map(|(_, e)| e).unwrap_or("");
        let bytes = validate_and_decode_wallpaper_b64(raw_b64, ext)?;
        let dest = security::resolve_contained_path(&wallpapers_dir, &fname)
            .ok_or_else(|| "Invalid wallpaper filename".to_string())?;
        fs::write(&dest, bytes).map_err(|e| e.to_string())?;
        let lower_fname = fname.to_ascii_lowercase();
        let is_vid = lower_fname.ends_with(".mp4") || lower_fname.ends_with(".webm");
        (fname, is_vid)
    } else {
        return Err("Missing wallpaper path or content".to_string());
    };

    let is_color = saved_filename.starts_with('#') || saved_filename.starts_with("rgb");
    let kind_str = if is_color {
        "color"
    } else if is_video {
        "video"
    } else {
        "image"
    };

    let wp_info = serde_json::json!({
        "slug": if is_color { "color" } else { saved_filename.trim_end_matches(".jpg").trim_end_matches(".png").trim_end_matches(".mp4").trim_end_matches(".webm").trim_end_matches(".svg") },
        "file": saved_filename,
        "kind": kind_str,
        "originalPath": src_path.unwrap_or(&saved_filename)
    });

    let mut s = settings::read_settings();
    if let Some(obj) = s.as_object_mut() {
        let mut theme_wps = obj.get("themeWallpapers").and_then(|v| v.as_object()).cloned().unwrap_or_default();
        theme_wps.insert(current_theme, wp_info.clone());
        obj.insert("themeWallpapers".to_string(), Value::Object(theme_wps));
        obj.insert("wallpaper".to_string(), wp_info.clone());
        if let Some(m) = obj.get_mut("mod").and_then(|m| m.as_object_mut()) {
            m.insert("wallpaperFile".to_string(), serde_json::json!(saved_filename));
            m.insert("wallpaperKind".to_string(), serde_json::json!(kind_str));
        }
        let _ = settings::write_settings(&s);
    }
    Ok(wp_info)
}

#[tauri::command]
pub fn wallpaper_clear(window: WebviewWindow, theme_name: Option<String>) -> Result<bool, String> {
    require_main_window(&window)?;
    let mut s = settings::read_settings();
    if let Some(obj) = s.as_object_mut() {
        obj.insert("wallpaper".to_string(), serde_json::json!(null));
        if let Some(m) = obj.get_mut("mod").and_then(|v| v.as_object_mut()) {
            m.remove("wallpaperFile");
            m.remove("wallpaperKind");
            m.remove("wallpaperOriginalPath");
        }
        let target_theme = theme_name
            .as_deref()
            .or_else(|| obj.get("theme").and_then(|v| v.as_str()))
            .map(|t| {
                t.trim()
                    .trim_matches('/')
                    .trim_matches('\\')
                    .trim_end_matches(".css")
                    .trim_end_matches(".eth")
                    .trim_end_matches(".json")
                    .trim_end_matches(".eth-theme")
                    .to_string()
            })
            .filter(|t| !t.is_empty() && t != "default");
        if let Some(t) = target_theme {
            let mut theme_wps = obj.get("themeWallpapers")
                .and_then(|v| v.as_object())
                .cloned()
                .unwrap_or_default();
            theme_wps.insert(t, serde_json::json!({ "file": null, "cleared": true }));
            obj.insert("themeWallpapers".to_string(), Value::Object(theme_wps));
        }
        let _ = settings::write_settings(&s);
    }
    Ok(true)
}

// --- Управление окном ---

#[tauri::command]
pub fn window_start_drag(window: WebviewWindow) -> Result<(), String> {
    require_main_window(&window)?;
    window.start_dragging().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn window_minimize(window: WebviewWindow) -> Result<(), String> {
    require_main_window(&window)?;
    window.minimize().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn window_maximize_toggle(window: WebviewWindow) -> Result<bool, String> {
    require_main_window(&window)?;
    let is_max = window.is_maximized().unwrap_or(false);
    let next_state = !is_max;
    if is_max {
        window.unmaximize().map_err(|e| e.to_string())?;
    } else {
        window.maximize().map_err(|e| e.to_string())?;
    }
    let _ = window.emit("ethernet:window-maximized-changed", next_state);
    Ok(next_state)
}

#[tauri::command]
pub fn window_fullscreen_toggle(window: WebviewWindow) -> Result<bool, String> {
    require_main_window(&window)?;
    let is_fs = window.is_fullscreen().unwrap_or(false);
    let next_state = !is_fs;
    window.set_fullscreen(next_state).map_err(|e| e.to_string())?;
    let _ = window.emit("ethernet:fullscreen-changed", next_state);
    Ok(next_state)
}

#[tauri::command]
pub fn window_close(app: tauri::AppHandle, window: WebviewWindow) -> Result<(), String> {
    require_main_window(&window)?;
    let s = settings::read_settings();
    let disable_close_to_tray = s.get("disableCloseToTray").and_then(|v| v.as_bool()).unwrap_or(false);
    if disable_close_to_tray {
        crate::tray_notif::quit_app(&app);
        Ok(())
    } else {
        window.hide().map_err(|e| e.to_string())
    }
}

#[tauri::command]
pub fn window_is_maximized(window: WebviewWindow) -> Result<bool, String> {
    require_main_window(&window)?;
    Ok(window.is_maximized().unwrap_or(false))
}

#[tauri::command]
pub fn window_set_zoom(window: WebviewWindow, scale: f64) -> Result<f64, String> {
    require_main_window(&window)?;
    if !scale.is_finite() {
        return Err("Invalid zoom scale".to_string());
    }
    let clamped = scale.clamp(0.75, 1.50);
    window.set_zoom(clamped).map_err(|e| e.to_string())?;
    Ok(clamped)
}

#[tauri::command]
pub fn set_window_title(window: WebviewWindow, title: String) -> Result<(), String> {
    require_main_window(&window)?;
    let clean = title.replace(" · Telegram Beta", "").replace(" · Telegram", "").replace(" · Ethernet", "").replace(" · ethernet", "");
    window.set_title(&clean).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_notifications_count(window: WebviewWindow, amount: u32, _is_muted: Option<bool>) -> Result<(), String> {
    require_main_window(&window)?;
    crate::tray_notif::apply_unread_badge(&window, amount);
    Ok(())
}

#[tauri::command]
pub fn open_new_window_cmd(window: WebviewWindow, url: String) -> Result<bool, String> {
    require_main_window(&window)?;
    if !security::is_safe_external_url(&url) {
        return Err("Blocked unsafe external URL scheme or format".to_string());
    }
    open::that(url.trim()).map(|_| true).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn mark_title_bar_overlay(window: WebviewWindow, _is_overlay: bool, _is_mobile: Option<bool>) -> Result<(), String> {
    require_main_window(&window)?;
    Ok(())
}

// --- Файловый диалог (rfd) ---

#[tauri::command]
pub async fn pick_file(window: WebviewWindow, kind: Option<String>) -> Result<Option<Value>, String> {
    require_main_window(&window)?;
    tokio::task::spawn_blocking(move || {
        let mut dialog = rfd::FileDialog::new();
        let is_binary = match kind.as_deref() {
            Some("wallpaper") | Some("media") | Some("image") | Some("video") => {
                dialog = dialog.add_filter("Images and Videos", &["png", "jpg", "jpeg", "webp", "gif", "svg", "mp4", "webm"]);
                true
            }
            Some("theme") | Some("css") | Some("eth") | Some("universal") => {
                dialog = dialog.add_filter("Ethernet Package (*.eth, *.css, *.json)", &["eth", "css", "json", "eth-theme"]);
                false
            }
            Some("plugin") | Some("js") => {
                dialog = dialog.add_filter("Ethernet Plugin (*.eth, *.js, *.json)", &["eth", "js", "json"]);
                false
            }
            _ => {
                dialog = dialog.add_filter("All Files", &["*"]);
                false
            }
        };

        if let Some(path) = dialog.pick_file() {
            let name = path.file_name().and_then(|f| f.to_str()).unwrap_or("file").to_string();
            let path_str = path.to_string_lossy().to_string();
            let content = if is_binary {
                let meta = fs::metadata(&path).map_err(|e| e.to_string())?;
                if meta.len() > MAX_WALLPAPER_BYTES as u64 {
                    return Err("Selected wallpaper file exceeds 50 MiB limit".to_string());
                }
                let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
                if !is_allowed_wallpaper_ext(&format!(".{}", ext)) {
                    return Err("Unsupported wallpaper file extension".to_string());
                }
                let bytes = fs::read(&path).map_err(|e| e.to_string())?;
                if !security::validate_wallpaper_bytes(&bytes, &ext) {
                    return Err("Selected file is not a valid image/video/SVG wallpaper".to_string());
                }
                register_approved_wallpaper_pick(&path);
                String::new()
            } else {
                let meta = fs::metadata(&path).map_err(|e| e.to_string())?;
                if meta.len() > MAX_TEXT_FILE_BYTES as u64 {
                    return Err("Selected file exceeds 20 MiB limit".to_string());
                }
                fs::read_to_string(&path).unwrap_or_default()
            };

            return Ok(Some(serde_json::json!({
                "name": name,
                "path": path_str,
                "content": content
            })));
        }
        Ok(None)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn save_file(window: WebviewWindow, payload: Value) -> Result<bool, String> {
    require_main_window(&window)?;
    tokio::task::spawn_blocking(move || {
        let raw_default = payload
            .get("defaultName")
            .or_else(|| payload.get("defaultPath"))
            .and_then(|v| v.as_str())
            .unwrap_or("theme.css");
        let raw_ext = payload.get("ext").and_then(|v| v.as_str()).unwrap_or("css");
        let filter_name = payload.get("filterName").and_then(|v| v.as_str()).unwrap_or("Theme / Export");
        let content = payload.get("content").and_then(|v| v.as_str()).unwrap_or("").to_string();

        let (safe_name, safe_ext) = prepare_save_file_params(raw_default, raw_ext, content.len())?;

        let res = rfd::FileDialog::new()
            .set_file_name(&safe_name)
            .add_filter(filter_name, &[safe_ext.as_str()])
            .save_file();

        if let Some(path) = res {
            let chosen_ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
            if !security::is_allowed_save_file_ext(chosen_ext) {
                return Err("Disallowed file extension".to_string());
            }
            fs::write(path, content).map_err(|e| e.to_string())?;
            return Ok(true);
        }
        Ok(false)
    })
    .await
    .map_err(|e| e.to_string())?
}

// --- Прокси и Сеть ---

fn default_proxy_settings() -> Value {
    serde_json::json!({
        "enabled": false,
        "activeProxyId": null,
        "proxies": [],
        "tgWsBypass": {
            "enabled": true,
            "edgeIp": crate::tg_proxy_bridge::DEFAULT_TG_WS_EDGE_IP
        }
    })
}

fn ensure_tg_ws_bypass_defaults(ps_obj: &mut serde_json::Map<String, Value>) {
    let entry = ps_obj
        .entry("tgWsBypass".to_string())
        .or_insert_with(|| {
            serde_json::json!({
                "enabled": true,
                "edgeIp": crate::tg_proxy_bridge::DEFAULT_TG_WS_EDGE_IP
            })
        });
    if !entry.is_object() {
        *entry = serde_json::json!({
            "enabled": true,
            "edgeIp": crate::tg_proxy_bridge::DEFAULT_TG_WS_EDGE_IP
        });
    }
    if let Some(obj) = entry.as_object_mut() {
        if !obj.contains_key("enabled") {
            obj.insert("enabled".to_string(), serde_json::json!(true));
        }
        let valid_ip = obj
            .get("edgeIp")
            .and_then(|v| v.as_str())
            .and_then(|s| crate::tg_proxy_bridge::validate_public_edge_ip(s).ok())
            .unwrap_or_else(|| crate::tg_proxy_bridge::DEFAULT_TG_WS_EDGE_IP.to_string());
        obj.insert("edgeIp".to_string(), Value::String(valid_ip));
    }
}

fn ensure_proxy_settings_obj(s: &mut Value) -> Result<&mut serde_json::Map<String, Value>, String> {
    let obj = s.as_object_mut().ok_or_else(|| "Invalid settings object".to_string())?;
    let entry = obj
        .entry("proxySettings".to_string())
        .or_insert_with(default_proxy_settings);
    if !entry.is_object() {
        *entry = default_proxy_settings();
    }
    entry.as_object_mut().ok_or_else(|| "Invalid proxySettings".to_string())
}

fn validate_and_normalize_proxy(proxy: &mut Value) -> Result<(), String> {
    let obj = proxy.as_object_mut().ok_or_else(|| "Proxy config must be an object".to_string())?;
    let proto = obj
        .get("protocol")
        .and_then(|v| v.as_str())
        .unwrap_or("mtproto")
        .trim()
        .to_ascii_lowercase();
    if !matches!(
        proto.as_str(),
        "mtproto" | "webproxy" | "socks5" | "socks4" | "http" | "https"
    ) {
        return Err("Unsupported proxy protocol".to_string());
    }
    let server = obj
        .get("server")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if !security::is_valid_proxy_host(&server) {
        return Err("Invalid proxy host".to_string());
    }
    let port = obj.get("port").and_then(|v| v.as_u64()).unwrap_or(0);
    if !(1..=65535).contains(&port) {
        return Err("Invalid proxy port (expected 1-65535)".to_string());
    }

    if proto == "mtproto" {
        let raw_secret = obj.get("secret").and_then(|v| v.as_str()).unwrap_or("").trim();
        let clean_secret = crate::tg_proxy_bridge::validate_mtproto_secret(raw_secret)?;
        obj.insert("secret".to_string(), Value::String(clean_secret));
        obj.remove("auth");
        obj.remove("path");
    } else if proto == "webproxy" {
        let raw_secret = obj.get("secret").and_then(|v| v.as_str()).unwrap_or("").trim();
        if raw_secret.is_empty() {
            obj.remove("secret");
        } else {
            let clean_secret = crate::tg_proxy_bridge::validate_mtproto_secret(raw_secret)?;
            obj.insert("secret".to_string(), Value::String(clean_secret));
        }
        let raw_path = obj.get("path").and_then(|v| v.as_str()).unwrap_or("").trim();
        let clean_path = crate::tg_proxy_bridge::validate_webproxy_path(raw_path)?;
        if clean_path.is_empty() {
            obj.remove("path");
        } else {
            obj.insert("path".to_string(), Value::String(clean_path));
        }
        obj.remove("auth");
    } else {
        obj.remove("secret");
        obj.remove("path");
    }

    let id = obj
        .get("id")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| format!("{}_{}_{}", proto, server, port));
    obj.insert("id".to_string(), Value::String(id));
    obj.insert("protocol".to_string(), Value::String(proto));
    obj.insert("server".to_string(), Value::String(server));
    obj.insert("port".to_string(), Value::Number(port.into()));
    Ok(())
}

fn decode_percent(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
            continue;
        }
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

#[tauri::command]
pub fn proxy_get_state(window: WebviewWindow) -> Result<Value, String> {
    require_main_window(&window)?;
    let s = settings::read_settings();
    let mut ps = s.get("proxySettings").cloned().unwrap_or_else(default_proxy_settings);
    if let Some(obj) = ps.as_object_mut() {
        ensure_tg_ws_bypass_defaults(obj);
    }
    Ok(ps)
}

#[tauri::command]
pub fn proxy_bypass_set(
    window: WebviewWindow,
    enabled: bool,
    edge_ip: Option<String>,
) -> Result<Value, String> {
    require_main_window(&window)?;
    let clean_ip = match edge_ip.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => crate::tg_proxy_bridge::validate_public_edge_ip(raw)?,
        None => crate::tg_proxy_bridge::DEFAULT_TG_WS_EDGE_IP.to_string(),
    };

    let mut s = settings::read_settings();
    let result_state = {
        let ps_obj = ensure_proxy_settings_obj(&mut s)?;
        ps_obj.insert(
            "tgWsBypass".to_string(),
            serde_json::json!({
                "enabled": enabled,
                "edgeIp": clean_ip
            }),
        );
        Value::Object(ps_obj.clone())
    };
    settings::write_settings(&s)?;
    crate::proxy_relay::reload_from_settings();
    crate::tg_proxy_bridge::reload_from_settings();
    Ok(result_state)
}

#[tauri::command]
pub async fn proxy_bypass_test_ping(
    window: WebviewWindow,
    edge_ip: Option<String>,
) -> Result<i64, String> {
    require_main_window(&window)?;
    {
        let lock = PROXY_PING_TIMES.get_or_init(|| Mutex::new(std::collections::VecDeque::new()));
        if let Ok(mut q) = lock.lock() {
            let now = Instant::now();
            while let Some(&front) = q.front() {
                if now.duration_since(front).as_secs_f64() > 10.0 {
                    q.pop_front();
                } else {
                    break;
                }
            }
            if q.len() >= 30 {
                return Err("Rate limit exceeded for proxy ping tests".to_string());
            }
            q.push_back(now);
        }
    }

    let clean_ip = match edge_ip.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => crate::tg_proxy_bridge::validate_public_edge_ip(raw)?,
        None => crate::tg_proxy_bridge::DEFAULT_TG_WS_EDGE_IP.to_string(),
    };
    crate::tg_proxy_bridge::test_ping_tg_ws_bypass(&clean_ip).await
}

#[tauri::command]
pub fn proxy_save(window: WebviewWindow, mut proxy: Value) -> Result<Value, String> {
    require_main_window(&window)?;
    validate_and_normalize_proxy(&mut proxy)?;
    let proxy_id = proxy
        .get("id")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string();

    let mut s = settings::read_settings();
    let result_state = {
        let ps_obj = ensure_proxy_settings_obj(&mut s)?;
        let proxies = ps_obj
            .entry("proxies".to_string())
            .or_insert_with(|| serde_json::json!([]));
        if !proxies.is_array() {
            *proxies = serde_json::json!([]);
        }
        if let Some(arr) = proxies.as_array_mut() {
            if let Some(existing) = arr
                .iter_mut()
                .find(|p| p.get("id").and_then(|v| v.as_str()) == Some(proxy_id.as_str()))
            {
                *existing = proxy.clone();
            } else {
                arr.push(proxy.clone());
            }
        }
        if ps_obj.get("activeProxyId").map_or(true, |v| v.is_null() || v.as_str().map_or(false, str::is_empty)) {
            ps_obj.insert("activeProxyId".to_string(), Value::String(proxy_id));
        }
        Value::Object(ps_obj.clone())
    };
    settings::write_settings(&s)?;
    crate::proxy_relay::reload_from_settings();
    crate::tg_proxy_bridge::reload_from_settings();
    Ok(result_state)
}

#[tauri::command]
pub fn proxy_delete(window: WebviewWindow, id: String) -> Result<Value, String> {
    require_main_window(&window)?;
    let mut s = settings::read_settings();
    let result_state = {
        let ps = ensure_proxy_settings_obj(&mut s)?;
        if let Some(arr) = ps.get_mut("proxies").and_then(|p| p.as_array_mut()) {
            arr.retain(|item| item.get("id").and_then(|v| v.as_str()) != Some(&id));
        }
        if ps.get("activeProxyId").and_then(|v| v.as_str()) == Some(&id) {
            ps.insert("activeProxyId".to_string(), Value::Null);
            ps.insert("enabled".to_string(), Value::Bool(false));
        }
        Value::Object(ps.clone())
    };
    settings::write_settings(&s)?;
    crate::proxy_relay::reload_from_settings();
    crate::tg_proxy_bridge::reload_from_settings();
    Ok(result_state)
}

#[tauri::command]
pub fn proxy_set_active(window: WebviewWindow, id: Option<String>) -> Result<Value, String> {
    require_main_window(&window)?;
    let mut s = settings::read_settings();
    let result_state = {
        let ps = ensure_proxy_settings_obj(&mut s)?;
        if let Some(ref target_id) = id {
            let exists = ps
                .get("proxies")
                .and_then(|p| p.as_array())
                .map_or(false, |arr| arr.iter().any(|p| p.get("id").and_then(|v| v.as_str()) == Some(target_id.as_str())));
            if !exists {
                return Err("Proxy not found".to_string());
            }
        }
        ps.insert("activeProxyId".to_string(), serde_json::json!(id));
        Value::Object(ps.clone())
    };
    settings::write_settings(&s)?;
    crate::proxy_relay::reload_from_settings();
    crate::tg_proxy_bridge::reload_from_settings();
    Ok(result_state)
}

#[tauri::command]
pub fn proxy_toggle(window: WebviewWindow, enabled: bool) -> Result<Value, String> {
    require_main_window(&window)?;
    let mut s = settings::read_settings();
    let result_state = {
        let ps = ensure_proxy_settings_obj(&mut s)?;
        ps.insert("enabled".to_string(), serde_json::json!(enabled));
        Value::Object(ps.clone())
    };
    settings::write_settings(&s)?;
    crate::proxy_relay::reload_from_settings();
    crate::tg_proxy_bridge::reload_from_settings();
    Ok(result_state)
}

fn parse_proxy_link_str(link: &str) -> Result<Option<Value>, String> {
    let link_str = link.trim();
    let lower = link_str.to_ascii_lowercase();

    // 1. MTProto (tg://proxy?... | https://t.me/proxy?... | http://t.me/proxy?...)
    if lower.starts_with("tg://proxy?")
        || lower.starts_with("https://t.me/proxy?")
        || lower.starts_with("http://t.me/proxy?")
    {
        if let Some(q_idx) = link_str.find('?') {
            let query = &link_str[q_idx + 1..];
            let mut server = String::new();
            let mut port: u16 = 443;
            let mut secret = String::new();

            for pair in query.split('&') {
                let mut parts = pair.splitn(2, '=');
                if let (Some(k), Some(v)) = (parts.next(), parts.next()) {
                    let dec = decode_percent(v);
                    match k.to_ascii_lowercase().as_str() {
                        "server" => server = dec.trim().to_string(),
                        "port" => {
                            port = dec.trim().parse::<u16>().unwrap_or(0);
                        }
                        "secret" => secret = dec.trim().to_string(),
                        _ => {}
                    }
                }
            }

            if security::is_valid_proxy_host(&server) && port > 0 {
                if let Ok(clean_secret) = crate::tg_proxy_bridge::validate_mtproto_secret(&secret) {
                    return Ok(Some(serde_json::json!({
                        "id": format!("mtproto_{}_{}", server, port),
                        "name": format!("MTProto {}:{}", server, port),
                        "protocol": "mtproto",
                        "server": server,
                        "port": port,
                        "secret": clean_secret,
                        "rawLink": link_str
                    })));
                }
            }
        }
        return Ok(None);
    }

    // 2. WEB Proxy (tg://webproxy?... | https://t.me/webproxy?... | http://t.me/webproxy?...)
    if lower.starts_with("tg://webproxy?")
        || lower.starts_with("https://t.me/webproxy?")
        || lower.starts_with("http://t.me/webproxy?")
    {
        if let Some(q_idx) = link_str.find('?') {
            let query = &link_str[q_idx + 1..];
            let mut server = String::new();
            let mut port: u16 = 443;
            let mut secret = String::new();
            let mut path = String::new();

            for pair in query.split('&') {
                let mut parts = pair.splitn(2, '=');
                if let (Some(k), Some(v)) = (parts.next(), parts.next()) {
                    let dec = decode_percent(v);
                    match k.to_ascii_lowercase().as_str() {
                        "server" => server = dec.trim().to_string(),
                        "port" => {
                            port = dec.trim().parse::<u16>().unwrap_or(0);
                        }
                        "secret" => secret = dec.trim().to_string(),
                        "path" => path = dec.trim().to_string(),
                        _ => {}
                    }
                }
            }

            if security::is_valid_proxy_host(&server) && port > 0 {
                let sec_opt = if secret.is_empty() {
                    None
                } else {
                    match crate::tg_proxy_bridge::validate_mtproto_secret(&secret) {
                        Ok(s) => Some(s),
                        Err(_) => return Ok(None),
                    }
                };
                let clean_path = match crate::tg_proxy_bridge::validate_webproxy_path(&path) {
                    Ok(p) => p,
                    Err(_) => return Ok(None),
                };
                let mut obj = serde_json::json!({
                    "id": format!("webproxy_{}_{}", server, port),
                    "name": format!("WEB {}:{}", server, port),
                    "protocol": "webproxy",
                    "server": server,
                    "port": port,
                    "rawLink": link_str
                });
                if let Some(s) = sec_opt {
                    obj["secret"] = Value::String(s);
                }
                if !clean_path.is_empty() {
                    obj["path"] = Value::String(clean_path);
                }
                return Ok(Some(obj));
            }
        }
        return Ok(None);
    }

    // 2.1 Direct WSS relay URL -> webproxy
    if lower.starts_with("wss://") {
        let rest = &link_str["wss://".len()..];
        let (authority, raw_path) = match rest.find(['/', '?']) {
            Some(idx) => (&rest[..idx], &rest[idx..]),
            None => (rest, ""),
        };
        let host_port = authority.rsplit_once('@').map(|(_, hp)| hp).unwrap_or(authority);
        let (server, port) = if host_port.starts_with('[') {
            if let Some(end_bracket) = host_port.find(']') {
                let h = &host_port[..=end_bracket];
                let p_str = host_port[end_bracket + 1..].trim_start_matches(':');
                let p = if p_str.is_empty() { 443 } else { p_str.parse::<u16>().unwrap_or(0) };
                (h.to_string(), p)
            } else {
                (String::new(), 0)
            }
        } else if let Some((h, p_str)) = host_port.rsplit_once(':') {
            (h.trim().to_string(), p_str.trim().parse::<u16>().unwrap_or(0))
        } else {
            (host_port.trim().to_string(), 443)
        };

        if security::is_valid_proxy_host(&server) && port > 0 {
            let path_only = raw_path.split('?').next().unwrap_or("");
            if let Ok(clean_path) = crate::tg_proxy_bridge::validate_webproxy_path(path_only) {
                let mut obj = serde_json::json!({
                    "id": format!("webproxy_{}_{}", server, port),
                    "name": format!("WEB {}:{}", server, port),
                    "protocol": "webproxy",
                    "server": server,
                    "port": port,
                    "rawLink": link_str
                });
                if !clean_path.is_empty() {
                    obj["path"] = Value::String(clean_path);
                }
                return Ok(Some(obj));
            }
        }
        return Ok(None);
    }

    // 3. SOCKS via tg://socks?
    if lower.starts_with("tg://socks?")
        || lower.starts_with("https://t.me/socks?")
        || lower.starts_with("http://t.me/socks?")
    {
        if let Some(q_idx) = link_str.find('?') {
            let query = &link_str[q_idx + 1..];
            let mut server = String::new();
            let mut port: u16 = 1080;
            let mut user = String::new();
            let mut pass = String::new();

            for pair in query.split('&') {
                let mut parts = pair.splitn(2, '=');
                if let (Some(k), Some(v)) = (parts.next(), parts.next()) {
                    let dec = decode_percent(v);
                    match k.to_ascii_lowercase().as_str() {
                        "server" => server = dec.trim().to_string(),
                        "port" => {
                            if let Ok(p) = dec.trim().parse::<u16>() {
                                port = p;
                            } else {
                                port = 0;
                            }
                        }
                        "user" | "username" => user = dec,
                        "pass" | "password" => pass = dec,
                        _ => {}
                    }
                }
            }

            if security::is_valid_proxy_host(&server) && port > 0 {
                return Ok(Some(serde_json::json!({
                    "id": format!("socks5_{}_{}", server, port),
                    "name": format!("SOCKS5 {}:{}", server, port),
                    "protocol": "socks5",
                    "server": server,
                    "port": port,
                    "auth": if !user.is_empty() || !pass.is_empty() {
                        Some(serde_json::json!({ "username": user, "password": pass }))
                    } else {
                        None
                    },
                    "rawLink": link_str
                })));
            }
        }
        return Ok(None);
    }

    for (prefix, proto, default_port) in [
        ("socks5://", "socks5", 1080u16),
        ("socks4://", "socks4", 1080u16),
        ("https://", "https", 443u16),
        ("http://", "http", 8080u16),
    ] {
        if lower.starts_with(prefix) {
            let rest = &link_str[prefix.len()..];
            let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
            let (auth_part, host_port) = match authority.rsplit_once('@') {
                Some((a, hp)) => (Some(a), hp),
                None => (None, authority),
            };
            let (server, port) = if host_port.starts_with('[') {
                if let Some(end_bracket) = host_port.find(']') {
                    let h = &host_port[..=end_bracket];
                    let p_str = host_port[end_bracket + 1..].trim_start_matches(':');
                    let p = if p_str.is_empty() { default_port } else { p_str.parse::<u16>().unwrap_or(0) };
                    (h.to_string(), p)
                } else {
                    (String::new(), 0)
                }
            } else if let Some((h, p_str)) = host_port.rsplit_once(':') {
                (h.trim().to_string(), p_str.trim().parse::<u16>().unwrap_or(0))
            } else {
                (host_port.trim().to_string(), default_port)
            };

            if security::is_valid_proxy_host(&server) && port > 0 {
                let auth = auth_part.and_then(|a| {
                    let (u, p) = match a.split_once(':') {
                        Some((u, p)) => (decode_percent(u), decode_percent(p)),
                        None => (decode_percent(a), String::new()),
                    };
                    if u.is_empty() && p.is_empty() {
                        None
                    } else {
                        Some(serde_json::json!({ "username": u, "password": p }))
                    }
                });
                return Ok(Some(serde_json::json!({
                    "id": format!("{}_{}_{}", proto, server, port),
                    "name": format!("{} {}:{}", proto.to_ascii_uppercase(), server, port),
                    "protocol": proto,
                    "server": server,
                    "port": port,
                    "auth": auth,
                    "rawLink": link_str
                })));
            }
            return Ok(None);
        }
    }

    Ok(None)
}

#[tauri::command]
pub fn proxy_parse_link(window: WebviewWindow, link: String) -> Result<Option<Value>, String> {
    require_main_window(&window)?;
    parse_proxy_link_str(&link)
}

#[tauri::command]
pub async fn proxy_test_ping(window: WebviewWindow, proxy: Value) -> Result<i64, String> {
    require_main_window(&window)?;
    {
        let lock = PROXY_PING_TIMES.get_or_init(|| Mutex::new(std::collections::VecDeque::new()));
        if let Ok(mut q) = lock.lock() {
            let now = Instant::now();
            while let Some(&front) = q.front() {
                if now.duration_since(front).as_secs_f64() > 10.0 {
                    q.pop_front();
                } else {
                    break;
                }
            }
            if q.len() >= 30 {
                return Err("Rate limit exceeded for proxy ping tests".to_string());
            }
            q.push_back(now);
        }
    }

    let protocol = proxy
        .get("protocol")
        .and_then(|v| v.as_str())
        .unwrap_or("socks5")
        .trim()
        .to_ascii_lowercase();
    let server = proxy.get("server").and_then(|v| v.as_str()).unwrap_or("").trim();
    let port = proxy.get("port").and_then(|v| v.as_u64()).unwrap_or(0);
    if !security::is_valid_proxy_host(server) || !(1..=65535).contains(&port) {
        return Err("Invalid proxy server or port".to_string());
    }
    let lower_server = server.to_ascii_lowercase();
    if lower_server == "0.0.0.0" || lower_server == "::" || lower_server == "[::]" || lower_server.starts_with("169.254.") {
        return Err("Disallowed proxy ping target".to_string());
    }

    if protocol == "mtproto" {
        let secret = proxy.get("secret").and_then(|v| v.as_str()).unwrap_or("").trim();
        return crate::tg_proxy_bridge::test_ping_mtproto(server, port as u16, secret).await;
    }
    if protocol == "webproxy" {
        let secret = proxy.get("secret").and_then(|v| v.as_str());
        let path = proxy.get("path").and_then(|v| v.as_str());
        return crate::tg_proxy_bridge::test_ping_webproxy(server, port as u16, secret, path).await;
    }

    let addr = format!("{}:{}", server, port);

    let start = Instant::now();
    let res = tokio::time::timeout(
        Duration::from_millis(5000),
        tokio::net::TcpStream::connect(&addr),
    ).await;

    match res {
        Ok(Ok(_stream)) => Ok(start.elapsed().as_millis() as i64),
        _ => Ok(-1),
    }
}

#[tauri::command]
pub async fn network_geo_info(window: WebviewWindow) -> Result<Value, String> {
    require_main_window(&window)?;
    tokio::task::spawn_blocking(|| {
        let s = settings::read_settings();
        let mut active_proxy: Option<(String, String, u64, Option<String>, Option<String>)> = None;
        let mut tunnel_mode = "direct".to_string();
        if let Some(ps) = s.get("proxySettings").and_then(|v| v.as_object()) {
            let enabled = ps.get("enabled").and_then(|v| v.as_bool()).unwrap_or(false);
            let active_id = ps.get("activeProxyId").and_then(|v| v.as_str()).unwrap_or("");
            if enabled && !active_id.is_empty() {
                if let Some(proxies) = ps.get("proxies").and_then(|v| v.as_array()) {
                    if let Some(proxy) = proxies.iter().find(|p| p.get("id").and_then(|v| v.as_str()) == Some(active_id)) {
                        let proto = proxy.get("protocol").and_then(|v| v.as_str()).unwrap_or("socks5").to_ascii_lowercase();
                        let server = proxy.get("server").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
                        let port = proxy.get("port").and_then(|v| v.as_u64()).unwrap_or(0);
                        if matches!(proto.as_str(), "mtproto" | "webproxy") {
                            tunnel_mode = proto;
                        } else if matches!(proto.as_str(), "socks5" | "socks4" | "http" | "https")
                            && security::is_valid_proxy_host(&server)
                            && (1..=65535).contains(&port)
                        {
                            let user = proxy.get("auth").and_then(|a| a.get("username")).and_then(|v| v.as_str()).map(str::to_string);
                            let pass = proxy.get("auth").and_then(|a| a.get("password")).and_then(|v| v.as_str()).map(str::to_string);
                            tunnel_mode = "custom".to_string();
                            active_proxy = Some((proto, server, port, user, pass));
                        }
                    }
                }
            }
        }
        if tunnel_mode == "direct" {
            let bypass_enabled = s
                .get("proxySettings")
                .and_then(|p| p.get("tgWsBypass"))
                .and_then(|b| b.get("enabled"))
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
            if bypass_enabled {
                tunnel_mode = "bypass".to_string();
            }
        }

        let escape_curl_val = |s: &str| -> String {
            s.replace('\\', "\\\\").replace('"', "\\\"").replace(['\r', '\n'], "")
        };

        let fetch_geo = |endpoint: &str| -> Option<Value> {
            use std::io::Write;
            use std::process::Stdio;

            #[cfg(target_os = "windows")]
            let mut cmd = std::process::Command::new(security::system_windows_binary("curl.exe"));
            #[cfg(not(target_os = "windows"))]
            let mut cmd = std::process::Command::new("curl");
            #[cfg(target_os = "windows")]
            {
                use std::os::windows::process::CommandExt;
                cmd.creation_flags(0x0800_0000);
            }
            cmd.args([
                "-sS",
                "--fail",
                "--proto",
                "=https",
                "--proto-redir",
                "=https",
                "--max-redirs",
                "3",
                "--connect-timeout",
                "5",
                "--max-filesize",
                "262144",
                "--max-time",
                "6",
                "--config",
                "-",
            ])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null());

            let mut cfg = String::new();
            if let Some((proto, server, port, user, pass)) = &active_proxy {
                if security::is_valid_proxy_host(server) {
                    let curl_proto = if proto == "socks5" { "socks5h" } else { proto.as_str() };
                    cfg.push_str(&format!("proxy = \"{}://{}:{}\"\n", curl_proto, escape_curl_val(server), port));
                    if user.is_some() || pass.is_some() {
                        let creds = format!(
                            "{}:{}",
                            user.as_deref().unwrap_or(""),
                            pass.as_deref().unwrap_or("")
                        );
                        cfg.push_str(&format!("proxy-user = \"{}\"\n", escape_curl_val(&creds)));
                    }
                }
            }
            cfg.push_str(&format!("url = \"{}\"\n", escape_curl_val(endpoint)));

            let mut child = cmd.spawn().ok()?;
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(cfg.as_bytes());
            }
            let output = child.wait_with_output().ok()?;
            if !output.status.success() {
                return None;
            }
            let parsed: Value = serde_json::from_slice(&output.stdout).ok()?;
            let ip = parsed.get("ip").and_then(|v| v.as_str())?;
            let country = parsed
                .get("country")
                .or_else(|| parsed.get("country_name"))
                .and_then(|v| v.as_str())
                .unwrap_or("Unknown");
            let city = parsed.get("city").and_then(|v| v.as_str()).unwrap_or("Unknown");
            Some(serde_json::json!({
                "ip": ip,
                "country": country,
                "city": city,
                "mode": tunnel_mode
            }))
        };

        fetch_geo("https://ipwho.is/")
            .or_else(|| fetch_geo("https://ipinfo.io/json"))
            .unwrap_or_else(|| {
                serde_json::json!({
                    "ip": "Unavailable",
                    "country": "Unknown",
                    "city": "Offline",
                    "mode": tunnel_mode
                })
            })
    })
    .await
    .map_err(|e| e.to_string())
}

// --- Системные уведомления и прочее ---

#[tauri::command]
pub async fn show_notification(app: tauri::AppHandle, window: WebviewWindow, payload: Value) -> Result<(), String> {
    require_main_window(&window)?;
    let s = settings::read_settings();
    if s.get("disableAllNotifications").and_then(|v| v.as_bool()).unwrap_or(false) {
        return Ok(());
    }

    let is_native = payload
        .get("isNative")
        .and_then(|v| v.as_bool())
        .unwrap_or_else(|| s.get("useNativeNotifications").and_then(|v| v.as_bool()).unwrap_or(false));

    if is_native {
        crate::tray_notif::show_native_notification(&app, &payload)
    } else {
        crate::tray_notif::show_custom_notification(&app, payload)
    }
}

#[tauri::command]
pub fn notif_ready(window: WebviewWindow) -> Result<Vec<Value>, String> {
    if window.label() != "notifications" {
        return Err("Forbidden".to_string());
    }
    Ok(crate::tray_notif::take_pending_notifications())
}

#[tauri::command]
pub fn notif_set_height(app: tauri::AppHandle, window: WebviewWindow, height: f64) -> Result<(), String> {
    if window.label() != "notifications" {
        return Err("Forbidden".to_string());
    }
    crate::tray_notif::set_notif_window_height(&app, &window, height)
}

#[tauri::command]
pub fn notif_ignore_mouse(window: WebviewWindow, ignore: bool) -> Result<(), String> {
    if window.label() != "notifications" {
        return Err("Forbidden".to_string());
    }
    window.set_ignore_cursor_events(ignore).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn notif_clicked(app: tauri::AppHandle, window: WebviewWindow, data: Value) -> Result<(), String> {
    if window.label() != "notifications" {
        return Err("Forbidden".to_string());
    }
    crate::tray_notif::show_main_window(&app);
    let _ = app.emit_to("main", "ethernet:notification-clicked", data);
    Ok(())
}

#[tauri::command]
pub fn tray_get_state(window: WebviewWindow) -> Result<Value, String> {
    if window.label() != "tray-menu" {
        return Err("Forbidden".to_string());
    }
    Ok(crate::tray_notif::get_tray_menu_state())
}

#[tauri::command]
pub fn tray_open(app: tauri::AppHandle, window: WebviewWindow) -> Result<(), String> {
    if window.label() != "tray-menu" {
        return Err("Forbidden".to_string());
    }
    let _ = window.hide();
    crate::tray_notif::show_main_window(&app);
    Ok(())
}

#[tauri::command]
pub fn tray_toggle_notifs(app: tauri::AppHandle, window: WebviewWindow) -> Result<Value, String> {
    if window.label() != "tray-menu" {
        return Err("Forbidden".to_string());
    }
    crate::tray_notif::toggle_notifications_from_tray(&app)
}

#[tauri::command]
pub async fn tray_quit(app: tauri::AppHandle, window: WebviewWindow) -> Result<(), String> {
    if window.label() != "tray-menu" {
        return Err("Forbidden".to_string());
    }
    crate::tray_notif::quit_app(&app);
    Ok(())
}

#[tauri::command]
pub fn notifications_disabled_get(window: WebviewWindow) -> Result<bool, String> {
    require_main_window(&window)?;
    let s = settings::read_settings();
    Ok(s.get("disableAllNotifications").and_then(|v| v.as_bool()).unwrap_or(false))
}

#[tauri::command]
pub fn notifications_disabled_set(window: WebviewWindow, disabled: bool) -> Result<bool, String> {
    require_main_window(&window)?;
    let mut s = settings::read_settings();
    if let Some(obj) = s.as_object_mut() {
        obj.insert("disableAllNotifications".to_string(), serde_json::json!(disabled));
        settings::write_settings(&s)?;
    }
    Ok(disabled)
}

#[tauri::command]
pub fn native_notifications_get(window: WebviewWindow) -> Result<bool, String> {
    require_main_window(&window)?;
    let s = settings::read_settings();
    Ok(s.get("useNativeNotifications").and_then(|v| v.as_bool()).unwrap_or(true))
}

#[tauri::command]
pub fn native_notifications_set(window: WebviewWindow, enabled: bool) -> Result<bool, String> {
    require_main_window(&window)?;
    let mut s = settings::read_settings();
    if let Some(obj) = s.as_object_mut() {
        obj.insert("useNativeNotifications".to_string(), serde_json::json!(enabled));
        settings::write_settings(&s)?;
    }
    Ok(enabled)
}

#[tauri::command]
pub fn close_to_tray_disabled_get(window: WebviewWindow) -> Result<bool, String> {
    require_main_window(&window)?;
    let s = settings::read_settings();
    Ok(s.get("disableCloseToTray").and_then(|v| v.as_bool()).unwrap_or(false))
}

#[tauri::command]
pub fn close_to_tray_disabled_set(window: WebviewWindow, disabled: bool) -> Result<bool, String> {
    require_main_window(&window)?;
    let mut s = settings::read_settings();
    if let Some(obj) = s.as_object_mut() {
        obj.insert("disableCloseToTray".to_string(), serde_json::json!(disabled));
        settings::write_settings(&s)?;
    }
    Ok(disabled)
}

#[tauri::command]
pub fn safe_mode_get(window: WebviewWindow) -> Result<bool, String> {
    require_main_window(&window)?;
    let s = settings::read_settings();
    Ok(s.get("safeMode").and_then(|v| v.as_bool()).unwrap_or(false))
}

#[tauri::command]
pub fn safe_mode_set(window: WebviewWindow, enabled: bool) -> Result<bool, String> {
    require_main_window(&window)?;
    let mut s = settings::read_settings();
    if let Some(obj) = s.as_object_mut() {
        obj.insert("safeMode".to_string(), serde_json::json!(enabled));
        if !enabled {
            obj.remove("lastCrashedPlugin");
        }
        settings::write_settings(&s)?;
    }
    Ok(enabled)
}

#[tauri::command]
pub fn last_crashed_plugin_get(window: WebviewWindow) -> Result<Value, String> {
    require_main_window(&window)?;
    let s = settings::read_settings();
    Ok(s.get("lastCrashedPlugin").cloned().unwrap_or(Value::Null))
}

#[tauri::command]
pub fn clear_last_crashed_plugin(window: WebviewWindow) -> Result<bool, String> {
    require_main_window(&window)?;
    let mut s = settings::read_settings();
    if let Some(obj) = s.as_object_mut() {
        obj.remove("lastCrashedPlugin");
        settings::write_settings(&s)?;
    }
    Ok(true)
}

#[tauri::command]
pub fn report_plugin_crash(window: WebviewWindow, plugin_id: String, error: Value) -> Result<Value, String> {
    require_main_window(&window)?;
    crate::plugins::report_plugin_crash(&plugin_id, &error)
}

#[tauri::command]
pub fn set_unread_count(window: WebviewWindow, count: i32) -> Result<(), String> {
    set_notifications_count(window, count.max(0) as u32, None)
}

#[tauri::command]
pub async fn media_get_system_state(window: WebviewWindow) -> Result<Value, String> {
    require_main_window(&window)?;
    tokio::task::spawn_blocking(crate::smtc::get_system_state)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn media_control_system(window: WebviewWindow, action: String, value: Option<Value>) -> Result<Value, String> {
    require_main_window(&window)?;
    tokio::task::spawn_blocking(move || crate::smtc::control_system(&action, value.as_ref()))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn trim_memory(window: WebviewWindow) -> Result<(), String> {
    require_main_window(&window)?;
    #[cfg(target_os = "windows")]
    crate::win_mem::trim_all_processes();
    Ok(())
}

#[cfg(target_os = "linux")]
fn read_pid_rss_mb(pid: u32) -> f64 {
    let Ok(status) = std::fs::read_to_string(format!("/proc/{}/status", pid)) else {
        return 0.0;
    };
    status
        .lines()
        .find_map(|line| {
            line.strip_prefix("VmRSS:")
                .and_then(|rest| rest.split_whitespace().next())
                .and_then(|s| s.parse::<f64>().ok())
        })
        .map(|kb| kb / 1024.0)
        .unwrap_or(0.0)
}

#[cfg(target_os = "linux")]
fn get_linux_tree_memory_mb() -> (f64, f64, u32) {
    let my_pid = std::process::id();
    let mut tree = std::collections::HashSet::new();
    tree.insert(my_pid);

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
                    if tree.insert(kid) {
                        stack.push(kid);
                    }
                }
            }
        }
    }

    let host_mb = read_pid_rss_mb(my_pid);
    let mut total_mb = 0.0;
    let mut count = 0u32;
    for pid in tree {
        let rss = read_pid_rss_mb(pid);
        if rss > 0.0 {
            total_mb += rss;
            count += 1;
        }
    }
    if count == 0 {
        count = 1;
    }
    (host_mb, total_mb, count)
}

#[tauri::command]
pub fn get_process_memory_stats(window: WebviewWindow) -> Result<Value, String> {
    require_main_window(&window)?;
    #[cfg(target_os = "windows")]
    {
        let (host_mb, total_mb, count) = crate::win_mem::get_tree_memory_mb();
        Ok(serde_json::json!({
            "hostMb": (host_mb * 10.0).round() / 10.0,
            "totalMb": (total_mb * 10.0).round() / 10.0,
            "processCount": count
        }))
    }
    #[cfg(target_os = "linux")]
    {
        let (host_mb, total_mb, count) = get_linux_tree_memory_mb();
        Ok(serde_json::json!({
            "hostMb": (host_mb * 10.0).round() / 10.0,
            "totalMb": (total_mb * 10.0).round() / 10.0,
            "processCount": count
        }))
    }
    #[cfg(all(not(target_os = "windows"), not(target_os = "linux")))]
    {
        Ok(serde_json::json!({
            "hostMb": 0.0,
            "totalMb": 0.0,
            "processCount": 1
        }))
    }
}

#[tauri::command]
pub fn translator_get_settings(window: WebviewWindow) -> Result<Value, String> {
    require_main_window(&window)?;
    Ok(crate::translations::get_settings())
}

#[tauri::command]
pub fn translator_set_settings(window: WebviewWindow, settings: Value) -> Result<Value, String> {
    require_main_window(&window)?;
    crate::translations::set_settings(settings)
}

#[tauri::command]
pub async fn translator_get_catalog(window: WebviewWindow, force_refresh: Option<bool>) -> Result<Value, String> {
    require_main_window(&window)?;
    crate::translations::get_catalog(force_refresh.unwrap_or(false)).await
}

#[tauri::command]
pub fn translator_list_installed(window: WebviewWindow) -> Result<Value, String> {
    require_main_window(&window)?;
    Ok(crate::translations::list_installed())
}

#[tauri::command]
pub async fn translator_download_pair(
    app: tauri::AppHandle,
    window: WebviewWindow,
    pair: String,
) -> Result<Value, String> {
    require_main_window(&window)?;
    crate::translations::download_pair(&app, &pair).await
}

#[tauri::command]
pub fn translator_delete_pair(window: WebviewWindow, pair: String) -> Result<bool, String> {
    require_main_window(&window)?;
    crate::translations::delete_pair(&pair)
}

#[tauri::command]
pub fn translator_clear_all(window: WebviewWindow) -> Result<bool, String> {
    require_main_window(&window)?;
    crate::translations::clear_all()
}

#[tauri::command]
pub fn transcriber_get_settings(window: WebviewWindow) -> Result<Value, String> {
    require_main_window(&window)?;
    Ok(crate::transcriptions::get_settings())
}

#[tauri::command]
pub fn transcriber_set_settings(window: WebviewWindow, settings: Value) -> Result<Value, String> {
    require_main_window(&window)?;
    crate::transcriptions::set_settings(settings)
}

#[tauri::command]
pub fn transcriber_list_models(window: WebviewWindow) -> Result<Value, String> {
    require_main_window(&window)?;
    Ok(crate::transcriptions::list_models())
}

#[tauri::command]
pub async fn transcriber_download_model(
    app: tauri::AppHandle,
    window: WebviewWindow,
    model: String,
) -> Result<Value, String> {
    require_main_window(&window)?;
    crate::transcriptions::download_model(&app, &model).await
}

#[tauri::command]
pub fn transcriber_delete_model(window: WebviewWindow, model: String) -> Result<bool, String> {
    require_main_window(&window)?;
    crate::transcriptions::delete_model(&model)
}

#[tauri::command]
pub fn transcriber_clear_all(window: WebviewWindow) -> Result<bool, String> {
    require_main_window(&window)?;
    crate::transcriptions::clear_all()
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine;

    #[test]
    fn wallpaper_data_uri_blocks_svg_xss() {
        let evil_b64 = base64::engine::general_purpose::STANDARD.encode("<svg onload=\"alert(1)\"><circle r=\"4\"/></svg>");
        assert!(!is_safe_wallpaper_data_uri(&format!("data:image/svg+xml;base64,{}", evil_b64)));
        assert!(!is_safe_wallpaper_data_uri("data:image/svg+xml,<svg><foreignObject><img onerror=alert(1)></foreignObject></svg>"));
        assert!(!is_safe_wallpaper_data_uri("data:text/html,<script>alert(1)</script>"));

        let safe_b64 = base64::engine::general_purpose::STANDARD.encode("<svg viewBox=\"0 0 10 10\"><rect width=\"10\" height=\"10\"/></svg>");
        assert!(is_safe_wallpaper_data_uri(&format!("data:image/svg+xml;base64,{}", safe_b64)));
        assert!(is_safe_wallpaper_data_uri("data:image/png;base64,iVBORw0KGgo="));
    }

    #[test]
    fn proxy_parse_link_parses_and_validates() {
        let p1 = parse_proxy_link_str("socks5://user%40a:p%3Ass@127.0.0.1:1080").unwrap().unwrap();
        assert_eq!(p1.get("protocol").and_then(Value::as_str), Some("socks5"));
        assert_eq!(p1.get("server").and_then(Value::as_str), Some("127.0.0.1"));
        assert_eq!(p1.get("port").and_then(Value::as_u64), Some(1080));
        assert_eq!(p1.get("auth").and_then(|a| a.get("username")).and_then(Value::as_str), Some("user@a"));

        let p2 = parse_proxy_link_str("https://t.me/socks?server=proxy.example.com&port=9050").unwrap().unwrap();
        assert_eq!(p2.get("server").and_then(Value::as_str), Some("proxy.example.com"));
        assert_eq!(p2.get("port").and_then(Value::as_u64), Some(9050));

        let mt = parse_proxy_link_str("tg://proxy?server=mt.example.com&port=443&secret=dd00112233445566778899aabbccddeeff").unwrap().unwrap();
        assert_eq!(mt.get("protocol").and_then(Value::as_str), Some("mtproto"));
        assert_eq!(mt.get("server").and_then(Value::as_str), Some("mt.example.com"));
        assert_eq!(mt.get("port").and_then(Value::as_u64), Some(443));
        assert_eq!(mt.get("secret").and_then(Value::as_str), Some("dd00112233445566778899aabbccddeeff"));

        let web1 = parse_proxy_link_str("tg://webproxy?server=web.example.com&port=443&secret=dd00112233445566778899aabbccddeeff").unwrap().unwrap();
        assert_eq!(web1.get("protocol").and_then(Value::as_str), Some("webproxy"));
        assert_eq!(web1.get("server").and_then(Value::as_str), Some("web.example.com"));

        let web2 = parse_proxy_link_str("wss://relay.example.com:8443/apiws").unwrap().unwrap();
        assert_eq!(web2.get("protocol").and_then(Value::as_str), Some("webproxy"));
        assert_eq!(web2.get("port").and_then(Value::as_u64), Some(8443));
        assert_eq!(web2.get("path").and_then(Value::as_str), Some("/apiws"));

        assert!(parse_proxy_link_str("tg://proxy?server=mt.example.com&port=443&secret=bad").unwrap().is_none());
        assert!(parse_proxy_link_str("socks5://--evil-flag:1080").unwrap().is_none());
    }

    #[test]
    fn wallpaper_validation_blocks_forged_bytes_and_xss_svg() {
        use base64::Engine;
        let fake_png = base64::engine::general_purpose::STANDARD.encode(b"secret=123");
        assert!(validate_and_decode_wallpaper_b64(&fake_png, "png").is_err());

        let evil_svg = base64::engine::general_purpose::STANDARD.encode(b"<svg onload=alert(1)></svg>");
        assert!(validate_and_decode_wallpaper_b64(&evil_svg, "svg").is_err());

        let real_png = base64::engine::general_purpose::STANDARD.encode(b"\x89PNG\r\n\x1a\nIHDR");
        assert!(validate_and_decode_wallpaper_b64(&real_png, "png").is_ok());
    }

    #[test]
    fn save_file_params_blocks_dangerous_extensions_and_oversized_content() {
        let (name, ext) = prepare_save_file_params("../dark.theme", "CSS", 128).unwrap();
        assert_eq!(ext, "css");
        assert!(name.ends_with(".css"));
        assert!(!name.contains('/'));

        assert!(prepare_save_file_params("payload.exe", "exe", 16).is_err());
        assert!(prepare_save_file_params("run.bat", "bat", 16).is_err());
        assert!(prepare_save_file_params("theme.css", "css", MAX_TEXT_FILE_BYTES + 1).is_err());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_memory_stats_reads_self_rss() {
        let (host_mb, total_mb, count) = get_linux_tree_memory_mb();
        assert!(host_mb > 0.0, "expected positive host RSS MB, got {}", host_mb);
        assert!(total_mb >= host_mb, "expected total_mb {} >= host_mb {}", total_mb, host_mb);
        assert!(count >= 1, "expected count >= 1, got {}", count);
    }
}
