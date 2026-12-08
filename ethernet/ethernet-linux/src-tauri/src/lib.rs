mod settings;
mod security;
mod crypto;
mod proxy_relay;
mod tg_proxy_bridge;
mod tray_notif;
mod plugins;
mod smtc;
mod protocol;
mod commands;
mod translations;
mod transcriptions;

use tauri::{Emitter, Manager};

#[cfg(target_os = "windows")]
pub mod win_mem {
    use std::mem::size_of;

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub struct PROCESSENTRY32W {
        pub dw_size: u32,
        pub cnt_usage: u32,
        pub th32_process_id: u32,
        pub th32_default_heap_id: usize,
        pub th32_module_id: u32,
        pub cnt_threads: u32,
        pub th32_parent_process_id: u32,
        pub pc_pri_class_base: i32,
        pub dw_flags: u32,
        pub sz_exe_file: [u16; 260],
    }

    #[repr(C)]
    #[derive(Copy, Clone, Default)]
    pub struct PROCESS_MEMORY_COUNTERS {
        pub cb: u32,
        pub page_fault_count: u32,
        pub peak_working_set_size: usize,
        pub working_set_size: usize,
        pub quota_peak_paged_pool_usage: usize,
        pub quota_paged_pool_usage: usize,
        pub quota_peak_non_paged_pool_usage: usize,
        pub quota_non_paged_pool_usage: usize,
        pub pagefile_usage: usize,
        pub peak_pagefile_usage: usize,
    }

    extern "system" {
        fn GetCurrentProcess() -> isize;
        fn GetCurrentProcessId() -> u32;
        fn CreateToolhelp32Snapshot(dw_flags: u32, th32_process_id: u32) -> isize;
        fn Process32FirstW(h_snapshot: isize, lppe: *mut PROCESSENTRY32W) -> i32;
        fn Process32NextW(h_snapshot: isize, lppe: *mut PROCESSENTRY32W) -> i32;
        fn OpenProcess(dw_desired_access: u32, b_inherit_handle: i32, dw_process_id: u32) -> isize;
        fn CloseHandle(h_object: isize) -> i32;
    }

    #[link(name = "psapi")]
    extern "system" {
        fn EmptyWorkingSet(h_process: isize) -> i32;
        fn GetProcessMemoryInfo(h_process: isize, ppsmps: *mut PROCESS_MEMORY_COUNTERS, cb: u32) -> i32;
    }

    const TH32CS_SNAPPROCESS: u32 = 0x00000002;
    const PROCESS_QUERY_INFORMATION: u32 = 0x0400;
    const PROCESS_SET_QUOTA: u32 = 0x0100;
    const INVALID_HANDLE_VALUE: isize = -1;

    /// Returns the PIDs of the current process and all its descendant processes (children, grandchildren, etc.).
    pub fn get_own_process_tree_pids() -> std::collections::HashSet<u32> {
        let mut tree = std::collections::HashSet::new();
        unsafe {
            let my_pid = GetCurrentProcessId();
            tree.insert(my_pid);

            let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snapshot == INVALID_HANDLE_VALUE || snapshot == 0 {
                return tree;
            }

            let mut entry = PROCESSENTRY32W {
                dw_size: size_of::<PROCESSENTRY32W>() as u32,
                cnt_usage: 0,
                th32_process_id: 0,
                th32_default_heap_id: 0,
                th32_module_id: 0,
                cnt_threads: 0,
                th32_parent_process_id: 0,
                pc_pri_class_base: 0,
                dw_flags: 0,
                sz_exe_file: [0; 260],
            };

            let mut pairs: Vec<(u32, u32)> = Vec::new();
            if Process32FirstW(snapshot, &mut entry) != 0 {
                loop {
                    if entry.th32_process_id != 0 {
                        pairs.push((entry.th32_process_id, entry.th32_parent_process_id));
                    }
                    if Process32NextW(snapshot, &mut entry) == 0 {
                        break;
                    }
                }
            }
            let _ = CloseHandle(snapshot);

            loop {
                let mut added = false;
                for &(pid, ppid) in &pairs {
                    if tree.contains(&ppid) && tree.insert(pid) {
                        added = true;
                    }
                }
                if !added {
                    break;
                }
            }
        }
        tree
    }

    pub fn trim_all_processes() {
        unsafe {
            let my_pid = GetCurrentProcessId();
            let my_handle = GetCurrentProcess();
            let _ = EmptyWorkingSet(my_handle);

            for pid in get_own_process_tree_pids() {
                if pid == 0 || pid == my_pid {
                    continue;
                }
                let h = OpenProcess(PROCESS_SET_QUOTA | PROCESS_QUERY_INFORMATION, 0, pid);
                if h != 0 && h != INVALID_HANDLE_VALUE {
                    let _ = EmptyWorkingSet(h);
                    let _ = CloseHandle(h);
                }
            }
        }
    }

    pub fn get_tree_memory_mb() -> (f64, f64, usize) {
        unsafe {
            let my_pid = GetCurrentProcessId();
            let my_handle = GetCurrentProcess();
            let mut host_ws = 0usize;
            let mut counters = PROCESS_MEMORY_COUNTERS::default();
            counters.cb = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
            if GetProcessMemoryInfo(my_handle, &mut counters, counters.cb) != 0 {
                host_ws = counters.working_set_size;
            }

            let mut total_ws = host_ws;
            let mut proc_count = 1;

            for pid in get_own_process_tree_pids() {
                if pid == 0 || pid == my_pid {
                    continue;
                }
                let h = OpenProcess(PROCESS_QUERY_INFORMATION, 0, pid);
                if h != 0 && h != INVALID_HANDLE_VALUE {
                    let mut c = PROCESS_MEMORY_COUNTERS::default();
                    c.cb = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
                    if GetProcessMemoryInfo(h, &mut c, c.cb) != 0 {
                        total_ws += c.working_set_size;
                        proc_count += 1;
                    }
                    let _ = CloseHandle(h);
                }
            }

            (host_ws as f64 / 1048576.0, total_ws as f64 / 1048576.0, proc_count)
        }
    }
}

pub(crate) fn is_valid_window_bounds(x: i32, y: i32, width: u32, height: u32) -> bool {
    width >= 480 && height >= 400 && x > -10_000 && y > -10_000 && x < 16_000 && y < 16_000
}

fn write_window_bounds(
    is_max: Option<bool>,
    pos: Option<tauri::PhysicalPosition<i32>>,
    size: Option<tauri::PhysicalSize<u32>>,
) {
    if let Some(is_max) = is_max {
        let mut s = settings::read_settings();
        if let Some(obj) = s.as_object_mut() {
            if is_max {
                if let Some(b) = obj.get_mut("windowBounds").and_then(|v| v.as_object_mut()) {
                    b.insert("isMaximized".to_string(), serde_json::json!(true));
                    let _ = settings::write_settings(&s);
                } else {
                    let (x, y) = pos.map(|p| (p.x, p.y)).unwrap_or((100, 100));
                    obj.insert("windowBounds".to_string(), serde_json::json!({
                        "x": x,
                        "y": y,
                        "width": 1280,
                        "height": 832,
                        "isMaximized": true
                    }));
                    let _ = settings::write_settings(&s);
                }
            } else if let (Some(pos), Some(size)) = (pos, size) {
                if is_valid_window_bounds(pos.x, pos.y, size.width, size.height) {
                    obj.insert("windowBounds".to_string(), serde_json::json!({
                        "x": pos.x,
                        "y": pos.y,
                        "width": size.width,
                        "height": size.height,
                        "isMaximized": false
                    }));
                    let _ = settings::write_settings(&s);
                }
            }
        }
    }
}

pub(crate) fn save_current_bounds(window: &tauri::Window) {
    if window.is_minimized().unwrap_or(false) {
        return;
    }
    write_window_bounds(
        window.is_maximized().ok(),
        window.outer_position().ok(),
        window.inner_size().ok(),
    );
}

fn save_current_bounds_throttled(window: &tauri::Window) {
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    static LAST_SAVE_MS: AtomicU64 = AtomicU64::new(0);
    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let prev = LAST_SAVE_MS.load(Ordering::Relaxed);
    if now_ms.saturating_sub(prev) < 250 {
        return;
    }
    LAST_SAVE_MS.store(now_ms, Ordering::Relaxed);
    save_current_bounds(window);
}

pub(crate) fn save_main_window_bounds(app: &tauri::AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        if window.is_minimized().unwrap_or(false) {
            return;
        }
        write_window_bounds(
            window.is_maximized().ok(),
            window.outer_position().ok(),
            window.inner_size().ok(),
        );
    }
}

pub(crate) fn is_main_window_candidate(title: &str, ex_style: isize, has_owner: bool) -> bool {
    const WS_EX_TOOLWINDOW: isize = 0x0000_0080;
    let trimmed = title.trim();
    !has_owner
        && (ex_style & WS_EX_TOOLWINDOW) == 0
        && !trimmed.is_empty()
        && trimmed != "ethernet-notifications"
        && trimmed != "ethernet-tray-menu"
}

#[cfg(target_os = "windows")]
mod win_single_instance {
    use std::collections::HashSet;
    use std::ffi::c_void;
    use std::mem::size_of;
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::null;

    use super::{is_main_window_candidate, win_mem};

    const ERROR_ALREADY_EXISTS: u32 = 183;
    const TH32CS_SNAPPROCESS: u32 = 0x0000_0002;
    const INVALID_HANDLE_VALUE: isize = -1;
    const GW_OWNER: u32 = 4;
    const GWL_EXSTYLE: i32 = -20;
    const SW_SHOW: i32 = 5;
    const SW_RESTORE: i32 = 9;

    extern "system" {
        fn CreateMutexW(lp_mutex_attributes: *const c_void, b_initial_owner: i32, lp_name: *const u16) -> isize;
        fn GetLastError() -> u32;
        fn CloseHandle(h_object: isize) -> i32;
        fn GetCurrentProcessId() -> u32;
        fn CreateToolhelp32Snapshot(dw_flags: u32, th32_process_id: u32) -> isize;
        fn Process32FirstW(h_snapshot: isize, lppe: *mut win_mem::PROCESSENTRY32W) -> i32;
        fn Process32NextW(h_snapshot: isize, lppe: *mut win_mem::PROCESSENTRY32W) -> i32;
    }

    #[link(name = "user32")]
    extern "system" {
        fn EnumWindows(lp_enum_func: unsafe extern "system" fn(isize, isize) -> i32, l_param: isize) -> i32;
        fn GetWindowThreadProcessId(h_wnd: isize, lpdw_process_id: *mut u32) -> u32;
        fn GetWindow(h_wnd: isize, u_cmd: u32) -> isize;
        fn GetWindowLongPtrW(h_wnd: isize, n_index: i32) -> isize;
        fn GetWindowTextW(h_wnd: isize, lp_string: *mut u16, n_max_count: i32) -> i32;
        fn IsIconic(h_wnd: isize) -> i32;
        fn ShowWindow(h_wnd: isize, n_cmd_show: i32) -> i32;
        fn SetForegroundWindow(h_wnd: isize) -> i32;
    }

    pub struct SingleInstanceGuard(isize);

    impl Drop for SingleInstanceGuard {
        fn drop(&mut self) {
            if self.0 != 0 {
                unsafe {
                    let _ = CloseHandle(self.0);
                }
                self.0 = 0;
            }
        }
    }

    struct SearchState {
        pids: HashSet<u32>,
        found_hwnd: isize,
    }

    fn collect_other_ethernet_pids() -> HashSet<u32> {
        let mut pids = HashSet::new();
        unsafe {
            let my_pid = GetCurrentProcessId();
            let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snapshot == INVALID_HANDLE_VALUE || snapshot == 0 {
                return pids;
            }
            let mut entry = win_mem::PROCESSENTRY32W {
                dw_size: size_of::<win_mem::PROCESSENTRY32W>() as u32,
                cnt_usage: 0,
                th32_process_id: 0,
                th32_default_heap_id: 0,
                th32_module_id: 0,
                cnt_threads: 0,
                th32_parent_process_id: 0,
                pc_pri_class_base: 0,
                dw_flags: 0,
                sz_exe_file: [0; 260],
            };
            if Process32FirstW(snapshot, &mut entry) != 0 {
                loop {
                    if entry.th32_process_id != 0 && entry.th32_process_id != my_pid {
                        let len = entry
                            .sz_exe_file
                            .iter()
                            .position(|&c| c == 0)
                            .unwrap_or(entry.sz_exe_file.len());
                        let name = String::from_utf16_lossy(&entry.sz_exe_file[..len]);
                        if name.eq_ignore_ascii_case("ethernet.exe") {
                            pids.insert(entry.th32_process_id);
                        }
                    }
                    if Process32NextW(snapshot, &mut entry) == 0 {
                        break;
                    }
                }
            }
            let _ = CloseHandle(snapshot);
        }
        pids
    }

    unsafe extern "system" fn enum_windows_cb(hwnd: isize, lparam: isize) -> i32 {
        let state = &mut *(lparam as *mut SearchState);
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if !state.pids.contains(&pid) {
            return 1;
        }
        let has_owner = GetWindow(hwnd, GW_OWNER) != 0;
        let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let mut title_buf = [0u16; 256];
        let title_len = GetWindowTextW(hwnd, title_buf.as_mut_ptr(), title_buf.len() as i32);
        let title = if title_len > 0 {
            String::from_utf16_lossy(&title_buf[..(title_len as usize).min(title_buf.len())])
        } else {
            String::new()
        };
        if is_main_window_candidate(&title, ex_style, has_owner) {
            state.found_hwnd = hwnd;
            return 0;
        }
        1
    }

    fn focus_existing_main_window() {
        let pids = collect_other_ethernet_pids();
        if pids.is_empty() {
            return;
        }
        let mut state = SearchState {
            pids,
            found_hwnd: 0,
        };
        unsafe {
            let _ = EnumWindows(enum_windows_cb, (&mut state as *mut SearchState) as isize);
            if state.found_hwnd != 0 {
                ShowWindow(state.found_hwnd, SW_SHOW);
                if IsIconic(state.found_hwnd) != 0 {
                    ShowWindow(state.found_hwnd, SW_RESTORE);
                }
                SetForegroundWindow(state.found_hwnd);
            }
        }
    }

    pub fn acquire_single_instance() -> Option<SingleInstanceGuard> {
        let mutex_name: Vec<u16> = std::ffi::OsStr::new("Local\\org.ethernet.desktop.SingleInstance")
            .encode_wide()
            .chain(Some(0))
            .collect();
        unsafe {
            let handle = CreateMutexW(null(), 0, mutex_name.as_ptr());
            if handle != 0 && GetLastError() == ERROR_ALREADY_EXISTS {
                let _ = CloseHandle(handle);
                focus_existing_main_window();
                return None;
            }
            Some(SingleInstanceGuard(handle))
        }
    }
}

fn setup_linux_proxy_env() {
    // WebKitGTK honours standard proxy env vars: route traffic through the local hot-swappable relay,
    // but keep loopback and the app protocol host direct.
    if let Some(relay_port) = proxy_relay::ensure_started() {
        let proxy_url = format!("http://127.0.0.1:{}", relay_port);
        for key in ["HTTP_PROXY", "http_proxy", "HTTPS_PROXY", "https_proxy"] {
            std::env::set_var(key, &proxy_url);
        }
        for key in ["NO_PROXY", "no_proxy"] {
            std::env::set_var(key, "localhost,127.0.0.1,app.localhost");
        }
    }
    let _ = tg_proxy_bridge::ensure_started();
}

fn is_allowed_window_navigation(label: &str, url: &tauri::Url) -> bool {
    if url.as_str() == "about:blank" {
        return true;
    }

    let is_http_local = url.scheme() == "http"
        && url.host_str() == Some("127.0.0.1")
        && protocol::http_server_port().is_some()
        && url.port() == protocol::http_server_port();

    let is_app_origin = is_http_local
        || (url.scheme() == "app" && url.host_str() == Some("localhost"))
        || ((url.scheme() == "http" || url.scheme() == "https") && url.host_str() == Some("app.localhost"));

    if !is_app_origin {
        return false;
    }

    let raw_path = url.path();
    let path = protocol::strip_session_path_prefix(raw_path).unwrap_or(raw_path);
    match label {
        "main" => path == "/" || path == "/index.html",
        "notifications" => path == "/ethernet/notifications.html" || path == "/hermes/notifications.html",
        "tray-menu" => path == "/ethernet/tray-menu.html" || path == "/hermes/tray-menu.html",
        _ => false,
    }
}

pub(crate) fn main_permission_policy(
    kind: tauri::webview::PermissionKind,
) -> tauri::webview::PermissionResponse {
    use tauri::webview::{PermissionKind, PermissionResponse};
    match kind {
        PermissionKind::FileSystemAccess
        | PermissionKind::AutomaticDownloads
        | PermissionKind::LocalFonts
        | PermissionKind::Midi
        | PermissionKind::Sensors
        | PermissionKind::WindowManagement
        | PermissionKind::ClipboardRead
        | PermissionKind::PointerLock
        | PermissionKind::MediaKeySystemAccess
        | PermissionKind::Other => PermissionResponse::Deny,
        PermissionKind::Microphone
        | PermissionKind::Camera
        | PermissionKind::Geolocation
        | PermissionKind::Notifications
        | PermissionKind::DisplayCapture
        | PermissionKind::Autoplay => PermissionResponse::Default,
        _ => PermissionResponse::Deny,
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[cfg(target_os = "windows")]
    let _single_instance_guard = match win_single_instance::acquire_single_instance() {
        Some(guard) => guard,
        None => return,
    };

    tray_notif::ensure_windows_aumid();

    setup_linux_proxy_env();

    tauri::Builder::default()
        .plugin(tauri_plugin_notification::init())
        .plugin(
            tauri::plugin::Builder::<tauri::Wry, ()>::new("ethernet-security")
                .on_navigation(|webview, url| is_allowed_window_navigation(webview.label(), url))
                .build(),
        )
        .register_uri_scheme_protocol("app", |_ctx, request| protocol::handle_app_request(request))
        .invoke_handler(tauri::generate_handler![
            // Themes
            commands::themes_list,
            commands::theme_read,
            commands::theme_save,
            commands::theme_delete,
            commands::theme_activate,
            // Plugins
            commands::plugins_list,
            commands::plugin_read,
            commands::plugin_save,
            commands::plugin_delete,
            commands::plugin_toggle,
            commands::plugin_set_permission,
            commands::plugin_inspect,
            // Mod
            commands::mod_get,
            commands::mod_set,
            // Wallpapers
            commands::wallpaper_set_file,
            commands::wallpaper_clear,
            // Window & Resizing
            commands::window_start_drag,
            commands::window_minimize,
            commands::window_maximize_toggle,
            commands::window_fullscreen_toggle,
            commands::window_close,
            commands::window_is_maximized,
            commands::window_set_zoom,
            commands::set_window_title,
            commands::set_notifications_count,
            commands::open_new_window_cmd,
            commands::mark_title_bar_overlay,
            // Dialogs
            commands::pick_file,
            commands::save_file,
            // Proxy & Network
            commands::proxy_get_state,
            commands::proxy_save,
            commands::proxy_delete,
            commands::proxy_set_active,
            commands::proxy_toggle,
            commands::proxy_parse_link,
            commands::proxy_test_ping,
            commands::proxy_bypass_set,
            commands::proxy_bypass_test_ping,
            commands::network_geo_info,
            // Notifications & Settings
            commands::show_notification,
            commands::notif_ready,
            commands::notif_clicked,
            commands::notif_set_height,
            commands::notif_ignore_mouse,
            commands::tray_get_state,
            commands::tray_open,
            commands::tray_toggle_notifs,
            commands::tray_quit,
            commands::notifications_disabled_get,
            commands::notifications_disabled_set,
            commands::native_notifications_get,
            commands::native_notifications_set,
            commands::close_to_tray_disabled_get,
            commands::close_to_tray_disabled_set,
            commands::safe_mode_get,
            commands::safe_mode_set,
            commands::last_crashed_plugin_get,
            commands::clear_last_crashed_plugin,
            commands::report_plugin_crash,
            commands::set_unread_count,
            // Memory & System
            commands::trim_memory,
            commands::get_process_memory_stats,
            commands::media_get_system_state,
            commands::media_control_system,
            // Translator
            commands::translator_get_settings,
            commands::translator_set_settings,
            commands::translator_get_catalog,
            commands::translator_list_installed,
            commands::translator_download_pair,
            commands::translator_delete_pair,
            commands::translator_clear_all,
            // Transcriber (Whisper ONNX)
            commands::transcriber_get_settings,
            commands::transcriber_set_settings,
            commands::transcriber_list_models,
            commands::transcriber_download_model,
            commands::transcriber_delete_model,
            commands::transcriber_clear_all,
        ])
        .setup(|app| {
            let res_dir = app.path().resource_dir().ok();
            settings::init_resource_dir(res_dir.clone());
            settings::seed_defaults_if_missing();
            let dist_dir = settings::get_dist_dir();
            eprintln!(
                "[ethernet] resource_dir={:?}, bundle_assets_dir={}, dist_dir={}, index_exists={}",
                res_dir,
                settings::get_bundle_assets_dir().display(),
                dist_dir.display(),
                dist_dir.join("index.html").exists(),
            );
            let _ = tray_notif::setup_tray(app.handle());

            let _ = protocol::ensure_http_server_started();
            eprintln!("[ethernet] main_url={}", protocol::app_url("/index.html"));
            let main_url_str = protocol::app_bootstrap_url("/index.html");
            let main_url: tauri::Url = main_url_str
                .parse()
                .map_err(|e| format!("{e}"))?;
            let mut builder = tauri::WebviewWindowBuilder::new(
                app,
                "main",
                tauri::WebviewUrl::External(main_url),
            )
            .title("ethernet")
            .inner_size(1280.0, 832.0)
            .min_inner_size(480.0, 400.0)
            .decorations(false)
            .resizable(true)
            .shadow(true)
            .on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny)
            .on_permission_request(|_, kind| main_permission_policy(kind))
            .on_download(|_, event| {
                if let tauri::webview::DownloadEvent::Requested { url, destination } = event {
                    if !security::is_allowed_download_url(&url) {
                        return false;
                    }
                    *destination = security::sanitize_download_destination(destination);
                }
                true
            });

            if let Some(icon) = app.default_window_icon().cloned() {
                builder = builder.icon(icon)?;
            }

            let window = builder.build()?;
            let s = settings::read_settings();
            if let Some(bounds) = s.get("windowBounds").and_then(|v| v.as_object()) {
                let w = bounds.get("width").and_then(|v| v.as_u64()).unwrap_or(1280) as u32;
                let h = bounds.get("height").and_then(|v| v.as_u64()).unwrap_or(832) as u32;
                let x = bounds.get("x").and_then(|v| v.as_i64()).unwrap_or(100) as i32;
                let y = bounds.get("y").and_then(|v| v.as_i64()).unwrap_or(100) as i32;
                let is_max = bounds.get("isMaximized").and_then(|v| v.as_bool()).unwrap_or(false);

                if is_valid_window_bounds(x, y, w, h) {
                    let _ = window.set_size(tauri::Size::Physical(tauri::PhysicalSize { width: w, height: h }));
                    let _ = window.set_position(tauri::Position::Physical(tauri::PhysicalPosition { x, y }));
                }
                if is_max {
                    let _ = window.maximize();
                }
            }
            if let Some(ui_scale) = s
                .get("mod")
                .and_then(|m| m.get("uiScale"))
                .and_then(|v| v.as_f64())
            {
                if ui_scale.is_finite() && (ui_scale - 100.0).abs() > 0.1 {
                    let _ = window.set_zoom((ui_scale / 100.0).clamp(0.75, 1.5));
                }
            }

            Ok(())
        })
        .on_window_event(|window, event| {
            match event {
                tauri::WindowEvent::Resized(_) if window.label() == "main" => {
                    let is_max = window.is_maximized().unwrap_or(false);
                    let _ = window.emit("ethernet:window-maximized-changed", is_max);
                    if let Ok(is_min) = window.is_minimized() {
                        if is_min {
                            #[cfg(target_os = "windows")]
                            win_mem::trim_all_processes();
                        } else {
                            save_current_bounds_throttled(window);
                        }
                    } else {
                        save_current_bounds_throttled(window);
                    }
                }
                tauri::WindowEvent::Moved(_) if window.label() == "main" => {
                    save_current_bounds_throttled(window);
                }
                tauri::WindowEvent::Focused(false) if window.label() == "main" => {
                    save_current_bounds(window);
                }
                tauri::WindowEvent::Focused(false) if window.label() == "tray-menu" => {
                    if !tray_notif::should_ignore_tray_blur() {
                        let _ = window.hide();
                    }
                }
                tauri::WindowEvent::CloseRequested { api, .. } if window.label() == "tray-menu" => {
                    if !tray_notif::is_quitting() {
                        api.prevent_close();
                        let _ = window.hide();
                    }
                }
                tauri::WindowEvent::CloseRequested { api, .. } if window.label() == "notifications" => {
                    if !tray_notif::is_quitting() {
                        api.prevent_close();
                        let _ = window.hide();
                    }
                }
                tauri::WindowEvent::Destroyed if window.label() == "notifications" => {
                    tray_notif::mark_notif_window_closed();
                }
                tauri::WindowEvent::CloseRequested { api, .. } if window.label() == "main" => {
                    save_current_bounds(window);
                    if !tray_notif::is_quitting() {
                        let s = settings::read_settings();
                        let disable_close_to_tray = s
                            .get("disableCloseToTray")
                            .and_then(|v| v.as_bool())
                            .unwrap_or(false);
                        if disable_close_to_tray {
                            tray_notif::quit_app(window.app_handle());
                        } else {
                            api.prevent_close();
                            let _ = window.hide();
                        }
                    }
                }
                tauri::WindowEvent::Destroyed if window.label() == "main" => {
                    save_current_bounds(window);
                }
                _ => {}
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

#[cfg(test)]
mod tests {
    use super::{
        is_allowed_window_navigation,
        is_main_window_candidate,
        is_valid_window_bounds,
        main_permission_policy,
    };
    use tauri::webview::{PermissionKind, PermissionResponse};

    #[test]
    fn window_bounds_validation_rejects_minimized_iconic_rect() {
        assert!(!is_valid_window_bounds(-32000, -32000, 144, 20));
        assert!(!is_valid_window_bounds(100, 100, 200, 100));
        assert!(is_valid_window_bounds(100, 100, 1280, 832));
        assert!(is_valid_window_bounds(-1920, 0, 1280, 832));
    }

    #[test]
    fn single_instance_window_filter_skips_auxiliary_and_tool_windows() {
        assert!(is_main_window_candidate("ethernet", 0, false));
        assert!(is_main_window_candidate("Saved Messages", 0x0004_0000, false));
        assert!(!is_main_window_candidate("ethernet-notifications", 0, false));
        assert!(!is_main_window_candidate("ethernet-tray-menu", 0, false));
        assert!(!is_main_window_candidate("ethernet", 0x0000_0080, false));
        assert!(!is_main_window_candidate("ethernet", 0, true));
        assert!(!is_main_window_candidate("   ", 0, false));
    }

    #[test]
    fn window_navigation_allowlist_blocks_external_and_wrong_paths() {
        let app_index: tauri::Url = "app://localhost/index.html".parse().unwrap();
        let app_plugin_html: tauri::Url = "app://localhost/ethernet/plugins/foo/evil.html".parse().unwrap();
        let http_app: tauri::Url = "http://app.localhost/ethernet/notifications.html".parse().unwrap();
        let tray_url: tauri::Url = "app://localhost/ethernet/tray-menu.html".parse().unwrap();
        let external: tauri::Url = "https://evil.example/phish".parse().unwrap();
        let blank: tauri::Url = "about:blank".parse().unwrap();

        assert!(is_allowed_window_navigation("main", &app_index));
        assert!(is_allowed_window_navigation("main", &blank));
        assert!(!is_allowed_window_navigation("main", &app_plugin_html));
        assert!(!is_allowed_window_navigation("main", &external));

        assert!(is_allowed_window_navigation("notifications", &http_app));
        assert!(!is_allowed_window_navigation("notifications", &app_index));
        assert!(!is_allowed_window_navigation("notifications", &external));

        assert!(is_allowed_window_navigation("tray-menu", &tray_url));
        assert!(!is_allowed_window_navigation("tray-menu", &app_index));
        assert!(!is_allowed_window_navigation("unknown", &app_index));
    }

    #[test]
    fn main_permission_policy_denies_high_risk_capabilities() {
        assert_eq!(main_permission_policy(PermissionKind::FileSystemAccess), PermissionResponse::Deny);
        assert_eq!(main_permission_policy(PermissionKind::AutomaticDownloads), PermissionResponse::Deny);
        assert_eq!(main_permission_policy(PermissionKind::ClipboardRead), PermissionResponse::Deny);
        assert_eq!(main_permission_policy(PermissionKind::LocalFonts), PermissionResponse::Deny);
        assert_eq!(main_permission_policy(PermissionKind::Midi), PermissionResponse::Deny);
        assert_eq!(main_permission_policy(PermissionKind::Sensors), PermissionResponse::Deny);
        assert_eq!(main_permission_policy(PermissionKind::WindowManagement), PermissionResponse::Deny);
        assert_eq!(main_permission_policy(PermissionKind::Other), PermissionResponse::Deny);

        assert_eq!(main_permission_policy(PermissionKind::Microphone), PermissionResponse::Default);
        assert_eq!(main_permission_policy(PermissionKind::Camera), PermissionResponse::Default);
        assert_eq!(main_permission_policy(PermissionKind::DisplayCapture), PermissionResponse::Default);
        assert_eq!(main_permission_policy(PermissionKind::Autoplay), PermissionResponse::Default);
    }
}
