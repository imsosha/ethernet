use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

use serde_json::{json, Value};
use tauri::image::Image;
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

use crate::settings;

const AUMID: &str = "org.ethernet.desktop";
const NOTIF_WIDTH: f64 = 380.0;
const MAX_NOTIF_HEIGHT: f64 = 360.0;
const TRAY_MENU_WIDTH: f64 = 140.0;
const TRAY_MENU_HEIGHT: f64 = 52.0;

static PENDING_NOTIFS: OnceLock<Mutex<Vec<Value>>> = OnceLock::new();
static NOTIF_READY: AtomicBool = AtomicBool::new(false);
static NOTIF_COUNTER: AtomicU64 = AtomicU64::new(1);
static NOTIF_BUILD_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
static TRAY_BUILD_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
static NOTIF_VISIBLE: AtomicBool = AtomicBool::new(false);
static NOTIF_ACTIVE_HEIGHT_PX: AtomicI32 = AtomicI32::new(0);
static NOTIF_RECT_PX: OnceLock<Mutex<(i32, i32, i32, i32)>> = OnceLock::new();
static NOTIF_HITTEST_RUNNING: AtomicBool = AtomicBool::new(false);
static IS_QUITTING: AtomicBool = AtomicBool::new(false);
static TRAY_LAST_SHOWN_MS: AtomicU64 = AtomicU64::new(0);
#[cfg(target_os = "windows")]
static SHORTCUT_REGISTERED: OnceLock<()> = OnceLock::new();

fn notif_rect_store() -> &'static Mutex<(i32, i32, i32, i32)> {
    NOTIF_RECT_PX.get_or_init(|| Mutex::new((0, 0, 0, 0)))
}

fn now_epoch_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn is_quitting() -> bool {
    IS_QUITTING.load(Ordering::SeqCst)
}

fn should_ignore_tray_blur_at(quitting: bool, now_ms: u64, last_shown_ms: u64) -> bool {
    quitting || (last_shown_ms > 0 && now_ms.saturating_sub(last_shown_ms) < 180)
}

pub fn should_ignore_tray_blur() -> bool {
    should_ignore_tray_blur_at(
        is_quitting(),
        now_epoch_ms(),
        TRAY_LAST_SHOWN_MS.load(Ordering::SeqCst),
    )
}

pub fn quit_app(app: &AppHandle) {
    if IS_QUITTING.swap(true, Ordering::SeqCst) {
        return;
    }

    crate::save_main_window_bounds(app);

    for (_, win) in app.webview_windows() {
        let _ = win.hide();
    }

    let _ = app.remove_tray_by_id("main-tray");

    let app_handle = app.clone();
    std::thread::spawn(move || {
        app_handle.exit(0);
        std::thread::sleep(std::time::Duration::from_millis(250));
        app_handle.cleanup_before_exit();
        std::process::exit(0);
    });
}

fn pending_store() -> &'static Mutex<Vec<Value>> {
    PENDING_NOTIFS.get_or_init(|| Mutex::new(Vec::new()))
}

fn notif_build_lock() -> &'static Mutex<()> {
    NOTIF_BUILD_LOCK.get_or_init(|| Mutex::new(()))
}

fn tray_build_lock() -> &'static Mutex<()> {
    TRAY_BUILD_LOCK.get_or_init(|| Mutex::new(()))
}

pub fn mark_notif_window_closed() {
    NOTIF_READY.store(false, Ordering::SeqCst);
    NOTIF_VISIBLE.store(false, Ordering::SeqCst);
    NOTIF_ACTIVE_HEIGHT_PX.store(0, Ordering::SeqCst);
}

#[cfg(target_os = "windows")]
fn to_wide_null(s: &str) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    std::ffi::OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

#[cfg(target_os = "windows")]
fn find_app_icon_path() -> Option<std::path::PathBuf> {
    let root = settings::get_root_dir();
    let candidates = [
        root.join("telegram-tauri").join("src-tauri").join("icons").join("icon.png"),
        root.join("telegram-tauri").join("src-tauri").join("icons").join("icon.ico"),
        root.join("client").join("public").join("icon-square-192x192.png"),
        root.join("client").join("dist").join("icon-192x192.png"),
        root.join("client").join("ethernet.ico"),
    ];
    for c in candidates {
        if c.exists() && c.is_file() {
            return Some(c);
        }
    }
    std::env::current_exe().ok()
}

#[cfg(target_os = "windows")]
fn find_shortcut_icon_path() -> Option<std::path::PathBuf> {
    let root = settings::get_root_dir();
    let candidates = [
        root.join("telegram-tauri").join("src-tauri").join("icons").join("icon.ico"),
        root.join("client").join("ethernet.ico"),
    ];
    for c in candidates {
        if c.exists() && c.is_file() {
            return Some(c);
        }
    }
    std::env::current_exe().ok()
}

#[cfg(target_os = "windows")]
fn ensure_start_menu_shortcut() {
    SHORTCUT_REGISTERED.get_or_init(|| {
        let Ok(exe) = std::env::current_exe() else {
            return;
        };
        let Some(appdata) = std::env::var_os("APPDATA") else {
            return;
        };
        let lnk_path = std::path::PathBuf::from(appdata)
            .join("Microsoft")
            .join("Windows")
            .join("Start Menu")
            .join("Programs")
            .join("ethernet.lnk");
        let exe_str = exe.to_string_lossy().into_owned();
        let icon_str = find_shortcut_icon_path()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|| exe_str.clone());
        let lnk_str = lnk_path.to_string_lossy().into_owned();

        // Spawn once on a background thread so startup stays instantaneous while
        // Windows Start Menu / Action Center learns System.AppUserModel.ID = org.ethernet.desktop.
        std::thread::spawn(move || {
            use std::os::windows::process::CommandExt;
            let ps_script = r#"
$ErrorActionPreference = 'Stop'
$src = @"
using System;
using System.Runtime.InteropServices;
using System.Runtime.InteropServices.ComTypes;
using System.Text;

public static class EthShortcut {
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
    link.SetDescription("ethernet");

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
[EthShortcut]::Create($env:ETH_LNK_PATH, $env:ETH_EXE_PATH, $env:ETH_ICON_PATH, $env:ETH_AUMID)
"#;
            let ps_bin = crate::security::system_windows_binary(r"WindowsPowerShell\v1.0\powershell.exe");
            let _ = std::process::Command::new(ps_bin)
                .env("ETH_LNK_PATH", &lnk_str)
                .env("ETH_EXE_PATH", &exe_str)
                .env("ETH_ICON_PATH", &icon_str)
                .env("ETH_AUMID", AUMID)
                .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", ps_script])
                .creation_flags(0x0800_0000)
                .output();
        });
    });
}

/// Registers HKCU AppUserModelId and Start Menu shortcut `org.ethernet.desktop`
/// with DisplayName = `ethernet` so Windows Toast notifications display `ethernet`.
#[cfg(target_os = "windows")]
pub fn ensure_windows_aumid() {
    use std::ptr::null_mut;

    #[link(name = "shell32")]
    extern "system" {
        fn SetCurrentProcessExplicitAppUserModelID(app_id: *const u16) -> i32;
    }

    #[link(name = "advapi32")]
    extern "system" {
        fn RegCreateKeyExW(
            h_key: isize,
            lp_sub_key: *const u16,
            reserved: u32,
            lp_class: *const u16,
            dw_options: u32,
            sam_desired: u32,
            lp_security_attributes: *mut core::ffi::c_void,
            phk_result: *mut isize,
            lpdw_disposition: *mut u32,
        ) -> i32;

        fn RegSetValueExW(
            h_key: isize,
            lp_value_name: *const u16,
            reserved: u32,
            dw_type: u32,
            lp_data: *const u8,
            cb_data: u32,
        ) -> i32;

        fn RegCloseKey(h_key: isize) -> i32;
    }

    const HKEY_CURRENT_USER: isize = -2147483647isize;
    const KEY_WRITE: u32 = 0x20006;
    const REG_SZ: u32 = 1;

    let aumid_w = to_wide_null(AUMID);
    unsafe {
        let _ = SetCurrentProcessExplicitAppUserModelID(aumid_w.as_ptr());
    }

    let subkey = to_wide_null(&format!("Software\\Classes\\AppUserModelId\\{}", AUMID));
    let mut h_key: isize = 0;
    let status = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            std::ptr::null(),
            0,
            KEY_WRITE,
            null_mut(),
            &mut h_key,
            null_mut(),
        )
    };
    if status == 0 && h_key != 0 {
        let val_name = to_wide_null("DisplayName");
        let display_val = to_wide_null("ethernet");
        unsafe {
            RegSetValueExW(
                h_key,
                val_name.as_ptr(),
                0,
                REG_SZ,
                display_val.as_ptr() as *const u8,
                (display_val.len() * 2) as u32,
            );
        }

        if let Some(icon_path) = find_app_icon_path() {
            let icon_name = to_wide_null("IconUri");
            let icon_val = to_wide_null(&icon_path.to_string_lossy());
            unsafe {
                RegSetValueExW(
                    h_key,
                    icon_name.as_ptr(),
                    0,
                    REG_SZ,
                    icon_val.as_ptr() as *const u8,
                    (icon_val.len() * 2) as u32,
                );
            }
        }
        unsafe {
            let _ = RegCloseKey(h_key);
        }
    }

    ensure_start_menu_shortcut();
}

#[cfg(not(target_os = "windows"))]
pub fn ensure_windows_aumid() {}

pub fn show_main_window(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
    }
}

pub fn get_tray_menu_state() -> Value {
    let s = settings::read_settings();
    let notifications_disabled = s
        .get("disableAllNotifications")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let accent_color = s
        .get("mod")
        .and_then(|m| m.get("accentColor").or_else(|| m.get("primaryColor")))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    json!({
        "notificationsDisabled": notifications_disabled,
        "accentColor": accent_color,
    })
}

pub fn toggle_notifications_from_tray(app: &AppHandle) -> Result<Value, String> {
    let mut s = settings::read_settings();
    let current = s
        .get("disableAllNotifications")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let next = !current;
    if let Some(obj) = s.as_object_mut() {
        obj.insert("disableAllNotifications".to_string(), Value::Bool(next));
        settings::write_settings(&s)?;
    }
    let _ = app.emit_to("main", "ethernet:notifications-disabled-changed", next);
    let state = get_tray_menu_state();
    let _ = app.emit_to("tray-menu", "ethernet:tray-state", state.clone());
    Ok(state)
}

fn find_monitor_for_point(app: &AppHandle, px: f64, py: f64) -> Option<tauri::Monitor> {
    if let Ok(monitors) = app.available_monitors() {
        for m in monitors {
            let pos = m.position();
            let size = m.size();
            let x0 = pos.x as f64;
            let y0 = pos.y as f64;
            let x1 = x0 + size.width as f64;
            let y1 = y0 + size.height as f64;
            if px >= x0 && px <= x1 && py >= y0 && py <= y1 {
                return Some(m);
            }
        }
    }
    app.primary_monitor().ok().flatten()
}

fn compute_tray_menu_position(app: &AppHandle, click_pos: PhysicalPosition<f64>) -> (f64, f64) {
    if let Some(monitor) = find_monitor_for_point(app, click_pos.x, click_pos.y) {
        let scale = monitor.scale_factor();
        let wa = monitor.work_area();
        let wa_x = wa.position.x as f64 / scale;
        let wa_y = wa.position.y as f64 / scale;
        let wa_w = wa.size.width as f64 / scale;
        let wa_h = wa.size.height as f64 / scale;

        let cx = click_pos.x / scale;
        let cy = click_pos.y / scale;

        let mut x = cx - TRAY_MENU_WIDTH / 2.0;
        if x + TRAY_MENU_WIDTH > wa_x + wa_w - 8.0 {
            x = wa_x + wa_w - TRAY_MENU_WIDTH - 8.0;
        }
        if x < wa_x + 8.0 {
            x = wa_x + 8.0;
        }

        // Open upward from bottom taskbar if cursor sits below work area center, otherwise downward
        let mut y = if cy > wa_y + wa_h / 2.0 {
            (cy - TRAY_MENU_HEIGHT - 10.0).min(wa_y + wa_h - TRAY_MENU_HEIGHT - 8.0)
        } else {
            (cy + 10.0).max(wa_y + 8.0)
        };
        y = y.clamp(wa_y + 8.0, (wa_y + wa_h - TRAY_MENU_HEIGHT - 8.0).max(wa_y + 8.0));

        return (x.round(), y.round());
    }
    (400.0, 400.0)
}

fn ensure_tray_menu_window(app: &AppHandle, click_pos: PhysicalPosition<f64>) -> Result<WebviewWindow, String> {
    let _guard = tray_build_lock().lock().map_err(|_| "Tray lock poisoned".to_string())?;
    if let Some(win) = app.get_webview_window("tray-menu") {
        return Ok(win);
    }
    let url: tauri::Url = crate::protocol::app_bootstrap_url("/ethernet/tray-menu.html")
        .parse()
        .map_err(|e| format!("{e}"))?;
    let (x, y) = compute_tray_menu_position(app, click_pos);
    let win = WebviewWindowBuilder::new(app, "tray-menu", WebviewUrl::External(url))
        .title("ethernet-tray-menu")
        .inner_size(TRAY_MENU_WIDTH, TRAY_MENU_HEIGHT)
        .position(x, y)
        .decorations(false)
        .transparent(true)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(false)
        .shadow(false)
        .visible(false)
        .on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny)
        .on_permission_request(|_, _| tauri::webview::PermissionResponse::Deny)
        .on_download(|_, _| false)
        .build()
        .map_err(|e| e.to_string())?;
    Ok(win)
}

fn toggle_tray_menu(app: &AppHandle, click_pos: PhysicalPosition<f64>) {
    let Ok(win) = ensure_tray_menu_window(app, click_pos) else {
        return;
    };
    if win.is_visible().unwrap_or(false) {
        let _ = win.hide();
        return;
    }
    let (x, y) = compute_tray_menu_position(app, click_pos);
    let _ = win.set_size(tauri::Size::Logical(tauri::LogicalSize::new(
        TRAY_MENU_WIDTH,
        TRAY_MENU_HEIGHT,
    )));
    let _ = win.set_position(tauri::Position::Logical(tauri::LogicalPosition::new(x, y)));
    let _ = app.emit_to("tray-menu", "ethernet:tray-state", get_tray_menu_state());
    TRAY_LAST_SHOWN_MS.store(now_epoch_ms(), Ordering::SeqCst);
    let _ = win.show();
    #[cfg(target_os = "windows")]
    win_notif::focus_tray_menu(&win);
    let _ = win.set_focus();
}

pub fn setup_tray(app: &AppHandle) -> Result<(), String> {
    let mut builder = TrayIconBuilder::with_id("main-tray")
        .tooltip("ethernet")
        .show_menu_on_left_click(false);

    if let Some(icon) = app.default_window_icon().cloned() {
        builder = builder.icon(icon);
    }

    builder
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button,
                button_state: MouseButtonState::Up,
                position,
                ..
            } = event
            {
                match button {
                    MouseButton::Left => show_main_window(tray.app_handle()),
                    MouseButton::Right => {
                        let app_handle = tray.app_handle().clone();
                        tauri::async_runtime::spawn(async move {
                            toggle_tray_menu(&app_handle, position);
                        });
                    }
                    _ => {}
                }
            }
        })
        .build(app)
        .map_err(|e| e.to_string())?;

    Ok(())
}

// --- Custom floating notification window (`notifications.html`) ---

fn compute_notif_position(app: &AppHandle, height: f64) -> (f64, f64) {
    if let Some(monitor) = app.primary_monitor().ok().flatten() {
        let scale = monitor.scale_factor();
        let wa = monitor.work_area();
        let wa_x = wa.position.x as f64 / scale;
        let wa_y = wa.position.y as f64 / scale;
        let wa_w = wa.size.width as f64 / scale;
        let wa_h = wa.size.height as f64 / scale;
        return (
            (wa_x + wa_w - NOTIF_WIDTH - 16.0).round(),
            (wa_y + wa_h - height - 16.0).round(),
        );
    }
    (800.0, 400.0)
}

#[cfg(target_os = "windows")]
fn compute_notif_rect_physical(app: &AppHandle, logical_height: f64) -> (i32, i32, i32, i32) {
    if let Some(monitor) = app.primary_monitor().ok().flatten() {
        let scale = monitor.scale_factor();
        let wa = monitor.work_area();
        let margin = (16.0 * scale).round() as i32;
        let pw = (NOTIF_WIDTH * scale).round().max(1.0) as i32;
        let ph = (logical_height * scale).round().max(1.0) as i32;
        let px = wa.position.x + (wa.size.width as i32) - pw - margin;
        let py = wa.position.y + (wa.size.height as i32) - ph - margin;
        return (px, py, pw, ph);
    }
    (800, 400, NOTIF_WIDTH as i32, logical_height as i32)
}

#[cfg(target_os = "windows")]
mod win_notif {
    use tauri::WebviewWindow;

    const GWL_EXSTYLE: i32 = -20;
    const WS_EX_TOPMOST: isize = 0x0000_0008;
    const WS_EX_TRANSPARENT: isize = 0x0000_0020;
    const WS_EX_TOOLWINDOW: isize = 0x0000_0080;
    const WS_EX_APPWINDOW: isize = 0x0004_0000;
    const WS_EX_NOACTIVATE: isize = 0x0800_0000;

    pub const HWND_TOPMOST: isize = -1;
    pub const SWP_NOSIZE: u32 = 0x0001;
    pub const SWP_NOMOVE: u32 = 0x0002;
    pub const SWP_NOACTIVATE: u32 = 0x0010;
    pub const SWP_FRAMECHANGED: u32 = 0x0020;
    pub const SWP_SHOWWINDOW: u32 = 0x0040;
    pub const SW_HIDE: i32 = 0;
    pub const SW_SHOWNOACTIVATE: i32 = 4;

    #[repr(C)]
    #[derive(Copy, Clone, Default)]
    struct POINT {
        x: i32,
        y: i32,
    }

    #[link(name = "user32")]
    extern "system" {
        fn GetWindowLongPtrW(h_wnd: isize, n_index: i32) -> isize;
        fn SetWindowLongPtrW(h_wnd: isize, n_index: i32, dw_new_long: isize) -> isize;
        fn SetWindowPos(
            h_wnd: isize,
            h_wnd_insert_after: isize,
            x: i32,
            y: i32,
            cx: i32,
            cy: i32,
            u_flags: u32,
        ) -> i32;
        fn ShowWindow(h_wnd: isize, n_cmd_show: i32) -> i32;
        fn SetForegroundWindow(h_wnd: isize) -> i32;
        fn GetCursorPos(lp_point: *mut POINT) -> i32;
    }

    pub fn focus_tray_menu(window: &WebviewWindow) {
        if let Some(hwnd) = hwnd_raw(window) {
            unsafe {
                SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
                );
                SetForegroundWindow(hwnd);
            }
        }
    }

    pub fn hwnd_raw(window: &WebviewWindow) -> Option<isize> {
        window.hwnd().ok().map(|h| h.0 as isize).filter(|&v| v != 0)
    }

    pub fn apply_notif_ex_style(window: &WebviewWindow, click_through: bool) -> Option<isize> {
        let hwnd = hwnd_raw(window)?;
        unsafe {
            let mut ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            ex |= WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
            ex &= !WS_EX_APPWINDOW;
            if click_through {
                ex |= WS_EX_TRANSPARENT;
            } else {
                ex &= !WS_EX_TRANSPARENT;
            }
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex);
        }
        Some(hwnd)
    }

    /// Toggles `WS_EX_TRANSPARENT` only when the flag actually changes, without
    /// triggering `SetWindowPos`/`ShowWindow` repaints on the WebView2 swapchain.
    pub fn set_click_through_fast(hwnd: isize, click_through: bool) {
        if hwnd == 0 {
            return;
        }
        unsafe {
            let cur = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let target = if click_through {
                cur | WS_EX_TRANSPARENT
            } else {
                cur & !WS_EX_TRANSPARENT
            };
            if target != cur {
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, target);
            }
        }
    }

    pub fn is_cursor_over_active_cards(px: i32, py: i32, pw: i32, ph: i32, active_h_px: i32) -> bool {
        if active_h_px <= 0 {
            return false;
        }
        let mut pt = POINT::default();
        if unsafe { GetCursorPos(&mut pt) } == 0 {
            return false;
        }
        pt.x >= px && pt.x < px + pw && pt.y >= py + ph - active_h_px && pt.y < py + ph
    }

    pub fn show_topmost_at(window: &WebviewWindow, x: i32, y: i32, w: i32, h: i32, click_through: bool) {
        if let Some(hwnd) = apply_notif_ex_style(window, click_through) {
            unsafe {
                ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    x,
                    y,
                    w,
                    h,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            }
        }
    }

    pub fn hide_overlay(window: &WebviewWindow) {
        if let Some(hwnd) = apply_notif_ex_style(window, true) {
            unsafe {
                ShowWindow(hwnd, SW_HIDE);
            }
        }
    }
}

#[cfg(target_os = "windows")]
fn ensure_notif_hittest_loop(hwnd: isize) {
    if hwnd == 0 || NOTIF_HITTEST_RUNNING.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(move || {
        loop {
            while NOTIF_VISIBLE.load(Ordering::SeqCst) && !is_quitting() {
                let active_h = NOTIF_ACTIVE_HEIGHT_PX.load(Ordering::SeqCst);
                let (px, py, pw, ph) = notif_rect_store()
                    .lock()
                    .map(|g| *g)
                    .unwrap_or((0, 0, 0, 0));
                let inside = win_notif::is_cursor_over_active_cards(px, py, pw, ph, active_h);
                win_notif::set_click_through_fast(hwnd, !inside);
                std::thread::sleep(std::time::Duration::from_millis(40));
            }
            NOTIF_HITTEST_RUNNING.store(false, Ordering::SeqCst);
            if NOTIF_VISIBLE.load(Ordering::SeqCst)
                && !is_quitting()
                && !NOTIF_HITTEST_RUNNING.swap(true, Ordering::SeqCst)
            {
                continue;
            }
            break;
        }
    });
}

pub fn ensure_notif_window(app: &AppHandle) -> Result<WebviewWindow, String> {
    let _guard = notif_build_lock().lock().map_err(|_| "Notif lock poisoned".to_string())?;
    if let Some(win) = app.get_webview_window("notifications") {
        #[cfg(target_os = "windows")]
        {
            win_notif::apply_notif_ex_style(&win, !win.is_visible().unwrap_or(false));
        }
        return Ok(win);
    }
    let url: tauri::Url = crate::protocol::app_bootstrap_url("/ethernet/notifications.html")
        .parse()
        .map_err(|e| format!("{e}"))?;
    let (x, y) = compute_notif_position(app, MAX_NOTIF_HEIGHT);
    let win = WebviewWindowBuilder::new(
        app,
        "notifications",
        WebviewUrl::External(url),
    )
    .title("ethernet-notifications")
    .inner_size(NOTIF_WIDTH, MAX_NOTIF_HEIGHT)
    .position(x, y)
    .decorations(false)
    .transparent(true)
    .always_on_top(true)
    .skip_taskbar(true)
    .resizable(false)
    .shadow(false)
    .focused(false)
    .visible(false)
    .on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny)
    .on_permission_request(|_, _| tauri::webview::PermissionResponse::Deny)
    .on_download(|_, _| false)
    .build()
    .map_err(|e| e.to_string())?;

    let _ = win.set_ignore_cursor_events(true);
    #[cfg(target_os = "windows")]
    {
        win_notif::apply_notif_ex_style(&win, true);
    }
    Ok(win)
}

fn ensure_notif_id(payload: &mut Value) {
    let has_non_empty_id = payload
        .get("id")
        .and_then(|v| v.as_str())
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false);
    if !has_non_empty_id {
        let seq = NOTIF_COUNTER.fetch_add(1, Ordering::Relaxed);
        if let Some(obj) = payload.as_object_mut() {
            obj.insert("id".to_string(), Value::String(format!("notif-{seq}")));
        }
    }
}

pub fn show_custom_notification(app: &AppHandle, mut payload: Value) -> Result<(), String> {
    ensure_notif_id(&mut payload);

    {
        let mut queue = pending_store()
            .lock()
            .map_err(|_| "Pending notifications lock poisoned".to_string())?;
        if queue.len() >= 10 {
            queue.remove(0);
        }
        queue.push(payload);
    }

    let win = ensure_notif_window(app)?;
    if NOTIF_READY.load(Ordering::SeqCst) {
        let _ = app.emit_to("notifications", "ethernet:notif-drain", ());
        let _ = win.eval("window.__ethDrainNotifs && window.__ethDrainNotifs()");
    }
    Ok(())
}

pub fn take_pending_notifications() -> Vec<Value> {
    if let Ok(mut queue) = pending_store().lock() {
        NOTIF_READY.store(true, Ordering::SeqCst);
        std::mem::take(&mut *queue)
    } else {
        Vec::new()
    }
}

pub fn set_notif_window_height(app: &AppHandle, window: &WebviewWindow, height: f64) -> Result<(), String> {
    if height <= 0.0 {
        NOTIF_ACTIVE_HEIGHT_PX.store(0, Ordering::SeqCst);
        NOTIF_VISIBLE.store(false, Ordering::SeqCst);
        let _ = window.set_ignore_cursor_events(true);
        #[cfg(target_os = "windows")]
        {
            win_notif::hide_overlay(window);
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = window.hide();
        }
        return Ok(());
    }

    #[cfg(target_os = "windows")]
    {
        let scale = app
            .primary_monitor()
            .ok()
            .flatten()
            .map(|m| m.scale_factor())
            .unwrap_or(1.0);
        let active_h_px = ((height + 16.0).min(MAX_NOTIF_HEIGHT) * scale).round() as i32;
        NOTIF_ACTIVE_HEIGHT_PX.store(active_h_px, Ordering::SeqCst);

        let rect @ (px, py, pw, ph) = compute_notif_rect_physical(app, MAX_NOTIF_HEIGHT);
        if let Ok(mut guard) = notif_rect_store().lock() {
            *guard = rect;
        }

        // Only show/position once at the fixed max overlay size (0 -> 1 cards);
        // subsequent height changes (1 -> 2 -> 3 cards) never resize or repaint the window.
        if !NOTIF_VISIBLE.swap(true, Ordering::SeqCst) {
            let inside = win_notif::is_cursor_over_active_cards(px, py, pw, ph, active_h_px);
            win_notif::show_topmost_at(window, px, py, pw, ph, !inside);
            if let Some(hwnd) = win_notif::hwnd_raw(window) {
                ensure_notif_hittest_loop(hwnd);
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let (x, y) = compute_notif_position(app, MAX_NOTIF_HEIGHT);
        if !NOTIF_VISIBLE.swap(true, Ordering::SeqCst) {
            let _ = window.set_size(tauri::Size::Logical(tauri::LogicalSize::new(NOTIF_WIDTH, MAX_NOTIF_HEIGHT)));
            let _ = window.set_position(tauri::Position::Logical(tauri::LogicalPosition::new(x, y)));
            let _ = window.set_always_on_top(true);
            let _ = window.set_ignore_cursor_events(false);
            let _ = window.show();
        }
    }
    Ok(())
}

#[cfg(target_os = "windows")]
static NATIVE_TOAST_TIMES: OnceLock<Mutex<std::collections::VecDeque<std::time::Instant>>> = OnceLock::new();
#[cfg(target_os = "windows")]
static NATIVE_TOAST_SEQ: AtomicU64 = AtomicU64::new(1);

pub fn show_native_notification(app: &AppHandle, payload: &Value) -> Result<(), String> {
    let title = payload.get("title").and_then(|v| v.as_str()).unwrap_or("ethernet");
    let raw_body = payload.get("body").and_then(|v| v.as_str()).unwrap_or("");
    let body = if raw_body.trim().is_empty() {
        "New message"
    } else {
        raw_body
    };

    #[cfg(target_os = "windows")]
    {
        use std::io::Write;
        use std::os::windows::process::CommandExt;

        {
            let lock = NATIVE_TOAST_TIMES.get_or_init(|| Mutex::new(std::collections::VecDeque::new()));
            if let Ok(mut queue) = lock.lock() {
                let now = std::time::Instant::now();
                while let Some(&front) = queue.front() {
                    if now.duration_since(front).as_secs_f64() > 2.0 {
                        queue.pop_front();
                    } else {
                        break;
                    }
                }
                if queue.len() >= 3 {
                    return Ok(());
                }
                if let Some(&back) = queue.back() {
                    if now.duration_since(back).as_millis() < 300 {
                        return Ok(());
                    }
                }
                queue.push_back(now);
            }
        }

        ensure_windows_aumid();

        let icon_uri = find_app_icon_path()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();

        // Write optional validated raster data-URI avatar to a unique file in private app cache
        let mut toast_img_path = icon_uri;
        if let Some(icon_str) = payload.get("icon").and_then(|v| v.as_str()) {
            let trimmed = icon_str.trim();
            let parsed_img = trimmed
                .strip_prefix("data:image/png;base64,")
                .map(|b| ("png", b))
                .or_else(|| trimmed.strip_prefix("data:image/jpeg;base64,").map(|b| ("jpg", b)))
                .or_else(|| trimmed.strip_prefix("data:image/webp;base64,").map(|b| ("webp", b)));
            if let Some((ext, b64_part)) = parsed_img {
                use base64::Engine;
                if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(b64_part.trim()) {
                    if bytes.len() <= 2 * 1024 * 1024 && crate::security::validate_wallpaper_bytes(&bytes, ext) {
                        let cache_dir = std::env::var_os("LOCALAPPDATA")
                            .map(std::path::PathBuf::from)
                            .map(|p| p.join("org.ethernet.desktop"))
                            .unwrap_or_else(std::env::temp_dir);
                        let _ = std::fs::create_dir_all(&cache_dir);
                        if !std::fs::symlink_metadata(&cache_dir)
                            .map(|m| m.file_type().is_symlink())
                            .unwrap_or(false)
                        {
                            if let Ok(entries) = std::fs::read_dir(&cache_dir) {
                                let now_sys = std::time::SystemTime::now();
                                for entry in entries.flatten() {
                                    let fname = entry.file_name().to_string_lossy().to_string();
                                    if fname.starts_with("toast-avatar-") {
                                        if let Ok(meta) = entry.metadata() {
                                            if let Ok(mod_t) = meta.modified() {
                                                if now_sys.duration_since(mod_t).map_or(false, |d| d.as_secs() > 30) {
                                                    let _ = std::fs::remove_file(entry.path());
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            let seq = NATIVE_TOAST_SEQ.fetch_add(1, Ordering::Relaxed);
                            let avatar_file = cache_dir.join(format!("toast-avatar-{}.{}", seq, ext));
                            if let Ok(mut f) = std::fs::OpenOptions::new()
                                .write(true)
                                .create_new(true)
                                .open(&avatar_file)
                            {
                                if f.write_all(&bytes).is_ok() {
                                    toast_img_path = avatar_file.to_string_lossy().into_owned();
                                }
                            }
                        }
                    }
                }
            }
        }

        let ps_script = r#"
[Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime] > $null;
[Windows.Data.Xml.Dom.XmlDocument, Windows.Data.Xml.Dom.XmlDocument, ContentType = WindowsRuntime] > $null;
$xml = New-Object Windows.Data.Xml.Dom.XmlDocument;
$xml.LoadXml('<toast><visual><binding template="ToastGeneric"><text id="1"></text><text id="2" hint-maxLines="3"></text></binding></visual></toast>');
$texts = $xml.GetElementsByTagName('text');
$texts.Item(0).AppendChild($xml.CreateTextNode($env:ETH_TOAST_TITLE)) > $null;
$texts.Item(1).AppendChild($xml.CreateTextNode($env:ETH_TOAST_BODY)) > $null;
if ($env:ETH_TOAST_ICON -and (Test-Path -LiteralPath $env:ETH_TOAST_ICON)) {
  try {
    $uri = [Uri]::new((Resolve-Path -LiteralPath $env:ETH_TOAST_ICON).ProviderPath).AbsoluteUri;
    $binding = $xml.GetElementsByTagName('binding').Item(0);
    $img = $xml.CreateElement('image');
    $img.SetAttribute('placement', 'appLogoOverride');
    $img.SetAttribute('hint-crop', 'circle');
    $img.SetAttribute('src', $uri);
    $binding.AppendChild($img) > $null;
  } catch {}
}
$toast = [Windows.UI.Notifications.ToastNotification]::new($xml);
$notifier = [Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier('org.ethernet.desktop');
$notifier.Show($toast);
"#;
        let _ = app;
        let ps_bin = crate::security::system_windows_binary(r"WindowsPowerShell\v1.0\powershell.exe");
        let _ = std::process::Command::new(ps_bin)
            .env("ETH_TOAST_TITLE", title)
            .env("ETH_TOAST_BODY", body)
            .env("ETH_TOAST_ICON", &toast_img_path)
            .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", ps_script])
            .creation_flags(0x0800_0000)
            .spawn();
        return Ok(());
    }

    #[cfg(not(target_os = "windows"))]
    {
        use tauri_plugin_notification::NotificationExt;
        app.notification()
            .builder()
            .title(title)
            .body(body)
            .show()
            .map_err(|e| e.to_string())
    }
}

// --- Windows Taskbar Overlay Badge (crisp native SM_CXSMICON RGBA) ---

#[cfg(target_os = "windows")]
fn get_small_icon_size() -> usize {
    #[link(name = "user32")]
    extern "system" {
        fn GetSystemMetrics(n_index: i32) -> i32;
    }
    const SM_CXSMICON: i32 = 49;
    let cx = unsafe { GetSystemMetrics(SM_CXSMICON) };
    (cx.clamp(16, 64)) as usize
}

#[cfg(not(target_os = "windows"))]
#[allow(dead_code)]
fn get_small_icon_size() -> usize {
    32
}

#[cfg(not(target_os = "windows"))]
fn digit_glyph_5x7(ch: char) -> [u8; 7] {
    match ch {
        '0' => [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110],
        '1' => [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        '2' => [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111],
        '3' => [0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110],
        '4' => [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
        '5' => [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
        '6' => [0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110],
        '7' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
        '8' => [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
        '9' => [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100],
        '+' => [0b00000, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0b00000],
        _ => [0; 7],
    }
}

#[cfg(target_os = "windows")]
mod win_badge_gdi {
    use std::ffi::c_void;
    use std::ptr::null_mut;
    use std::sync::OnceLock;

    static PRIVATE_ROUNDED_FONTS: OnceLock<()> = OnceLock::new();

    #[repr(C)]
    #[derive(Copy, Clone, Default)]
    struct RECT {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    #[repr(C)]
    #[derive(Copy, Clone, Default)]
    struct BITMAPINFOHEADER {
        bi_size: u32,
        bi_width: i32,
        bi_height: i32,
        bi_planes: u16,
        bi_bit_count: u16,
        bi_compression: u32,
        bi_size_image: u32,
        bi_x_pels_per_meter: i32,
        bi_y_pels_per_meter: i32,
        bi_clr_used: u32,
        bi_clr_important: u32,
    }

    #[repr(C)]
    #[derive(Copy, Clone, Default)]
    struct BITMAPINFO {
        bmi_header: BITMAPINFOHEADER,
        bmi_colors: [u32; 1],
    }

    const BI_RGB: u32 = 0;
    const DIB_RGB_COLORS: u32 = 0;
    const TRANSPARENT: i32 = 1;
    const FW_HEAVY: i32 = 900;
    const DEFAULT_CHARSET: u32 = 1;
    const OUT_DEFAULT_PRECIS: u32 = 0;
    const CLIP_DEFAULT_PRECIS: u32 = 0;
    const ANTIALIASED_QUALITY: u32 = 4;
    const DEFAULT_PITCH: u32 = 0;
    const FR_PRIVATE: u32 = 0x10;

    const DT_CENTER: u32 = 0x0000_0001;
    const DT_VCENTER: u32 = 0x0000_0004;
    const DT_SINGLELINE: u32 = 0x0000_0020;
    const DT_CALCRECT: u32 = 0x0000_0400;
    const DT_NOPREFIX: u32 = 0x0000_0800;

    #[link(name = "gdi32")]
    extern "system" {
        fn CreateCompatibleDC(hdc: isize) -> isize;
        fn DeleteDC(hdc: isize) -> i32;
        fn SelectObject(hdc: isize, h: isize) -> isize;
        fn DeleteObject(ho: isize) -> i32;
        fn SetBkMode(hdc: isize, mode: i32) -> i32;
        fn SetTextColor(hdc: isize, color: u32) -> u32;
        fn CreateDIBSection(
            hdc: isize,
            pbmi: *const BITMAPINFO,
            usage: u32,
            ppv_bits: *mut *mut c_void,
            h_section: isize,
            offset: u32,
        ) -> isize;
        fn CreateFontW(
            c_height: i32,
            c_width: i32,
            c_escapement: i32,
            c_orientation: i32,
            c_weight: i32,
            b_italic: u32,
            b_underline: u32,
            b_strike_out: u32,
            i_char_set: u32,
            i_out_precision: u32,
            i_clip_precision: u32,
            i_quality: u32,
            i_pitch_and_family: u32,
            psz_face_name: *const u16,
        ) -> isize;
        fn GetTextFaceW(hdc: isize, c: i32, lp_name: *mut u16) -> i32;
        fn AddFontResourceExW(name: *const u16, fl: u32, res: *mut c_void) -> i32;
        fn GdiFlush() -> i32;
    }

    #[link(name = "user32")]
    extern "system" {
        fn DrawTextW(hdc: isize, lpch_text: *const u16, cch_text: i32, lprc: *mut RECT, format: u32) -> i32;
    }

    fn ensure_private_rounded_fonts() {
        PRIVATE_ROUNDED_FONTS.get_or_init(|| {
            let Some(local_appdata) = std::env::var_os("LOCALAPPDATA") else {
                return;
            };
            let user_fonts = std::path::PathBuf::from(local_appdata)
                .join("Microsoft")
                .join("Windows")
                .join("Fonts");
            if let Ok(entries) = std::fs::read_dir(&user_fonts) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    let name = path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    if name.starts_with("sf-pro-rounded")
                        || name.starts_with("sfprorounded")
                        || name.starts_with("nunito")
                    {
                        let wide = crate::tray_notif::to_wide_null(&path.to_string_lossy());
                        unsafe {
                            let _ = AddFontResourceExW(wide.as_ptr(), FR_PRIVATE, null_mut());
                        }
                    }
                }
            }
        });
    }

    fn make_font(height_px: i32, face: &str) -> isize {
        let face_w = crate::tray_notif::to_wide_null(face);
        unsafe {
            CreateFontW(
                -height_px.max(8),
                0,
                0,
                0,
                FW_HEAVY,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                ANTIALIASED_QUALITY,
                DEFAULT_PITCH,
                face_w.as_ptr(),
            )
        }
    }

    fn pick_rounded_font(hdc: isize, height_px: i32) -> isize {
        ensure_private_rounded_fonts();
        // Prefer SF Pro Rounded (never SF Pro Display), falling back cleanly if missing on host
        let candidates = ["SF Pro Rounded", "Nunito", "Segoe UI Variable Text", "Segoe UI"];
        for (idx, face) in candidates.iter().enumerate() {
            let hfont = make_font(height_px, face);
            if hfont == 0 {
                continue;
            }
            if idx + 1 == candidates.len() {
                return hfont;
            }
            unsafe {
                let prev = SelectObject(hdc, hfont);
                let mut buf = [0u16; 64];
                let n = GetTextFaceW(hdc, buf.len() as i32, buf.as_mut_ptr());
                SelectObject(hdc, prev);
                if n > 0 {
                    let actual = String::from_utf16_lossy(&buf[..n as usize]);
                    if actual.trim_end_matches('\0').eq_ignore_ascii_case(face) {
                        return hfont;
                    }
                }
                DeleteObject(hfont);
            }
        }
        0
    }

    pub fn render_sf_rounded_circle_badge(
        text: &str,
        size: usize,
        bg_color: (u8, u8, u8),
        fg_color: (u8, u8, u8),
    ) -> Option<Vec<u8>> {
        let w = size.clamp(16, 64);
        let ss = w * 4;

        unsafe {
            let hdc = CreateCompatibleDC(0);
            if hdc == 0 {
                return None;
            }

            let bmi = BITMAPINFO {
                bmi_header: BITMAPINFOHEADER {
                    bi_size: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    bi_width: ss as i32,
                    bi_height: -(ss as i32),
                    bi_planes: 1,
                    bi_bit_count: 32,
                    bi_compression: BI_RGB,
                    ..Default::default()
                },
                bmi_colors: [0],
            };

            let mut bits_ptr: *mut c_void = null_mut();
            let hbmp = CreateDIBSection(hdc, &bmi, DIB_RGB_COLORS, &mut bits_ptr, 0, 0);
            if hbmp == 0 || bits_ptr.is_null() {
                DeleteDC(hdc);
                return None;
            }

            let ss_bytes = ss * ss * 4;
            std::ptr::write_bytes(bits_ptr as *mut u8, 0, ss_bytes);

            let prev_bmp = SelectObject(hdc, hbmp);
            SetBkMode(hdc, TRANSPARENT);
            SetTextColor(hdc, 0x00FFFFFF);

            let max_allowed_w = ((ss as f32) * 0.76).round() as i32;

            if text == "9+" {
                let mut main_h = (ss as f32 * 0.62).round() as i32;
                let mut plus_h = (main_h as f32 * 0.60).round().max(4.0) as i32;

                let mut hfont_main = pick_rounded_font(hdc, main_h);
                let mut hfont_plus = pick_rounded_font(hdc, plus_h);
                if hfont_main == 0 || hfont_plus == 0 {
                    if hfont_main != 0 { DeleteObject(hfont_main); }
                    if hfont_plus != 0 { DeleteObject(hfont_plus); }
                    SelectObject(hdc, prev_bmp);
                    DeleteObject(hbmp);
                    DeleteDC(hdc);
                    return None;
                }

                let nine_w = crate::tray_notif::to_wide_null("9");
                let plus_w = crate::tray_notif::to_wide_null("+");

                let measure = |hfont: isize, wtxt: &[u16]| -> (i32, i32) {
                    SelectObject(hdc, hfont);
                    let mut r = RECT { left: 0, top: 0, right: ss as i32, bottom: ss as i32 };
                    DrawTextW(hdc, wtxt.as_ptr(), -1, &mut r, DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX);
                    ((r.right - r.left).max(1), (r.bottom - r.top).max(1))
                };

                let (mut w9, mut h9) = measure(hfont_main, &nine_w);
                let (mut wp, mut hp) = measure(hfont_plus, &plus_w);
                let overlap = (ss as f32 * 0.03).round() as i32;
                let mut total_w = (w9 + wp - overlap).max(1);

                if total_w > max_allowed_w && max_allowed_w > 4 {
                    let scale = max_allowed_w as f32 / total_w as f32;
                    main_h = ((main_h as f32) * scale).floor().max(4.0) as i32;
                    plus_h = ((plus_h as f32) * scale).floor().max(4.0) as i32;
                    let new_main = pick_rounded_font(hdc, main_h);
                    let new_plus = pick_rounded_font(hdc, plus_h);
                    if new_main != 0 && new_plus != 0 {
                        DeleteObject(hfont_main);
                        DeleteObject(hfont_plus);
                        hfont_main = new_main;
                        hfont_plus = new_plus;
                        let m9 = measure(hfont_main, &nine_w);
                        let mp = measure(hfont_plus, &plus_w);
                        w9 = m9.0;
                        h9 = m9.1;
                        wp = mp.0;
                        hp = mp.1;
                        total_w = (w9 + wp - overlap).max(1);
                    } else {
                        if new_main != 0 { DeleteObject(new_main); }
                        if new_plus != 0 { DeleteObject(new_plus); }
                    }
                }

                let start_x = ((ss as i32) - total_w) / 2;
                let y9 = ((ss as i32) - h9) / 2;
                let yp = ((ss as i32) - hp) / 2 - (main_h / 12);

                let prev_font = SelectObject(hdc, hfont_main);
                let mut r9 = RECT { left: start_x, top: y9, right: start_x + w9, bottom: y9 + h9 };
                DrawTextW(hdc, nine_w.as_ptr(), -1, &mut r9, DT_SINGLELINE | DT_NOPREFIX);

                SelectObject(hdc, hfont_plus);
                let xp = start_x + w9 - overlap;
                let mut rp = RECT { left: xp, top: yp, right: xp + wp, bottom: yp + hp };
                DrawTextW(hdc, plus_w.as_ptr(), -1, &mut rp, DT_SINGLELINE | DT_NOPREFIX);
                GdiFlush();

                SelectObject(hdc, prev_font);
                DeleteObject(hfont_main);
                DeleteObject(hfont_plus);
            } else {
                let char_count = text.chars().count();
                let mut font_h = match char_count {
                    1 => (ss as f32 * 0.72).round() as i32,
                    2 => (ss as f32 * 0.56).round() as i32,
                    _ => (ss as f32 * 0.42).round() as i32,
                };

                let text_w = crate::tray_notif::to_wide_null(text);
                let mut hfont = pick_rounded_font(hdc, font_h);
                if hfont == 0 {
                    SelectObject(hdc, prev_bmp);
                    DeleteObject(hbmp);
                    DeleteDC(hdc);
                    return None;
                }

                let prev_font = SelectObject(hdc, hfont);
                let mut calc_rect = RECT {
                    left: 0,
                    top: 0,
                    right: ss as i32,
                    bottom: ss as i32,
                };
                DrawTextW(
                    hdc,
                    text_w.as_ptr(),
                    -1,
                    &mut calc_rect,
                    DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX,
                );
                let measured_w = (calc_rect.right - calc_rect.left).max(1);
                if measured_w > max_allowed_w && max_allowed_w > 4 {
                    font_h = ((font_h as f32) * (max_allowed_w as f32 / measured_w as f32)).floor() as i32;
                    let resized = pick_rounded_font(hdc, font_h);
                    if resized != 0 {
                        SelectObject(hdc, resized);
                        DeleteObject(hfont);
                        hfont = resized;
                    }
                }

                let mut draw_rect = RECT {
                    left: 0,
                    top: 0,
                    right: ss as i32,
                    bottom: ss as i32,
                };
                DrawTextW(
                    hdc,
                    text_w.as_ptr(),
                    -1,
                    &mut draw_rect,
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
                );
                GdiFlush();

                SelectObject(hdc, prev_font);
                DeleteObject(hfont);
            }

            let dib = std::slice::from_raw_parts(bits_ptr as *const u8, ss_bytes);
            let mut text_mask = vec![0.0f32; ss * ss];
            let mut min_x = ss;
            let mut min_y = ss;
            let mut max_x = 0usize;
            let mut max_y = 0usize;
            for py in 0..ss {
                for px in 0..ss {
                    let idx = (py * ss + px) * 4;
                    let v = (dib[idx] as f32 + dib[idx + 1] as f32 + dib[idx + 2] as f32) / (3.0 * 255.0);
                    text_mask[py * ss + px] = v;
                    if v > 0.05 {
                        if px < min_x { min_x = px; }
                        if px > max_x { max_x = px; }
                        if py < min_y { min_y = py; }
                        if py > max_y { max_y = py; }
                    }
                }
            }

            SelectObject(hdc, prev_bmp);
            DeleteObject(hbmp);
            DeleteDC(hdc);

            // Optically center the inked glyph bounding box inside the circle center
            let center = (ss as f32 - 1.0) * 0.5;
            let (shift_x, shift_y) = if min_x <= max_x && min_y <= max_y {
                let gx = (min_x as f32 + max_x as f32) * 0.5;
                let gy = (min_y as f32 + max_y as f32) * 0.5;
                ((gx - center).round() as isize, (gy - center).round() as isize)
            } else {
                (0, 0)
            };

            let radius = (ss as f32) * 0.475;
            let mut rgba = vec![0u8; w * w * 4];
            for y in 0..w {
                for x in 0..w {
                    let mut circle_sum = 0.0f32;
                    let mut text_sum = 0.0f32;
                    for sy in 0..4 {
                        let py = y * 4 + sy;
                        let src_y = py as isize + shift_y;
                        let dy = py as f32 - center;
                        for sx in 0..4 {
                            let px = x * 4 + sx;
                            let src_x = px as isize + shift_x;
                            let dx = px as f32 - center;
                            let dist = (dx * dx + dy * dy).sqrt();
                            let ca = (radius + 0.5 - dist).clamp(0.0, 1.0);
                            circle_sum += ca;
                            if src_x >= 0 && src_x < ss as isize && src_y >= 0 && src_y < ss as isize {
                                text_sum += text_mask[src_y as usize * ss + src_x as usize];
                            }
                        }
                    }

                    let circle_a = (circle_sum / 16.0).clamp(0.0, 1.0);
                    if circle_a <= 0.005 {
                        continue;
                    }
                    let fg_raw = (text_sum / 16.0).clamp(0.0, 1.0);
                    let fg = if fg_raw > 0.01 { fg_raw.powf(0.85).clamp(0.0, 1.0) } else { 0.0 };

                    // Theme accent circle with theme text color
                    let idx = (y * w + x) * 4;
                    rgba[idx] = (bg_color.0 as f32 + (fg_color.0 as f32 - bg_color.0 as f32) * fg).round().clamp(0.0, 255.0) as u8;
                    rgba[idx + 1] = (bg_color.1 as f32 + (fg_color.1 as f32 - bg_color.1 as f32) * fg).round().clamp(0.0, 255.0) as u8;
                    rgba[idx + 2] = (bg_color.2 as f32 + (fg_color.2 as f32 - bg_color.2 as f32) * fg).round().clamp(0.0, 255.0) as u8;
                    rgba[idx + 3] = (circle_a * 255.0).round().clamp(0.0, 255.0) as u8;
                }
            }

            Some(rgba)
        }
    }
}

fn parse_css_color(raw: &str) -> Option<(u8, u8, u8)> {
    let s = raw.trim();
    if let Some(hex) = s.strip_prefix('#') {
        if hex.len() == 6 {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            return Some((r, g, b));
        }
        if hex.len() == 3 {
            let r = u8::from_str_radix(&hex[0..1], 16).ok()? * 17;
            let g = u8::from_str_radix(&hex[1..2], 16).ok()? * 17;
            let b = u8::from_str_radix(&hex[2..3], 16).ok()? * 17;
            return Some((r, g, b));
        }
    }
    if let Some(inner) = s.strip_prefix("rgb(").and_then(|v| v.strip_suffix(')')) {
        let parts: Vec<&str> = inner.split(',').map(|p| p.trim()).collect();
        if parts.len() == 3 {
            let r = parts[0].parse::<u8>().ok()?;
            let g = parts[1].parse::<u8>().ok()?;
            let b = parts[2].parse::<u8>().ok()?;
            return Some((r, g, b));
        }
    }
    None
}

fn get_badge_colors() -> ((u8, u8, u8), (u8, u8, u8)) {
    let s = crate::settings::read_settings();
    let colors = s.get("mod").and_then(|m| m.get("colors")).and_then(|c| c.as_object());

    let bg = colors
        .and_then(|c| c.get("--color-primary").or_else(|| c.get("--color-active")))
        .and_then(|v| v.as_str())
        .and_then(parse_css_color)
        .unwrap_or((230, 92, 152)); // default eth #e65c98

    let fg = colors
        .and_then(|c| c.get("--color-text"))
        .and_then(|v| v.as_str())
        .and_then(parse_css_color)
        .unwrap_or((231, 231, 231)); // default eth #e7e7e7

    (bg, fg)
}

pub fn render_badge_rgba_sized(count: u32, size: usize) -> Vec<u8> {
    let w = size.clamp(16, 64);
    let text = if count > 9 {
        "9+".to_string()
    } else {
        count.to_string()
    };
    let (bg_color, fg_color) = get_badge_colors();

    #[cfg(target_os = "windows")]
    {
        if let Some(rgba) = win_badge_gdi::render_sf_rounded_circle_badge(&text, w, bg_color, fg_color) {
            return rgba;
        }
        vec![0u8; w * w * 4]
    }

    // Fallback when running on non-Windows: theme accent circle + theme text color
    #[cfg(not(target_os = "windows"))]
    {
        let mut rgba = vec![0u8; w * w * 4];
        let center = (w as f32 - 1.0) * 0.5;
        let radius = (w as f32) * 0.475;
        for y in 0..w {
            let dy = y as f32 - center;
            for x in 0..w {
                let dx = x as f32 - center;
                let ca = (radius + 0.5 - (dx * dx + dy * dy).sqrt()).clamp(0.0, 1.0);
                if ca > 0.01 {
                    let idx = (y * w + x) * 4;
                    rgba[idx] = bg_color.0;
                    rgba[idx + 1] = bg_color.1;
                    rgba[idx + 2] = bg_color.2;
                    rgba[idx + 3] = (ca * 255.0).round().clamp(0.0, 255.0) as u8;
                }
            }
        }
        let chars: Vec<char> = text.chars().collect();
        let gw = 5usize;
        let gh = 7usize;
        let scale = if w >= 28 { 2usize } else { 1usize };
        let gap = 1usize;
        let char_w = gw * scale;
        let total_w = chars.len() * char_w + chars.len().saturating_sub(1) * gap;
        let total_h = gh * scale;
        let start_x = ((w as isize - total_w as isize) / 2).max(0) as usize;
        let start_y = ((w as isize - total_h as isize + 1) / 2).max(0) as usize;
        for (ci, ch) in chars.iter().enumerate() {
            let ox = start_x + ci * (char_w + gap);
            let rows = digit_glyph_5x7(*ch);
            for (row, bits) in rows.iter().enumerate() {
                for col in 0..gw {
                    if (bits >> (gw - 1 - col)) & 1 == 1 {
                        for sy in 0..scale {
                            for sx in 0..scale {
                                let px = ox + col * scale + sx;
                                let py = start_y + row * scale + sy;
                                if px < w && py < w {
                                    let idx = (py * w + px) * 4;
                                    rgba[idx] = fg_color.0;
                                    rgba[idx + 1] = fg_color.1;
                                    rgba[idx + 2] = fg_color.2;
                                    rgba[idx + 3] = 255;
                                }
                            }
                        }
                    }
                }
            }
        }
        rgba
    }
}

#[allow(dead_code)]
fn render_badge_rgba(count: u32) -> Vec<u8> {
    render_badge_rgba_sized(count, 32)
}

pub fn apply_unread_badge(window: &WebviewWindow, amount: u32) {
    if amount > 0 {
        let _ = window.set_badge_count(Some(amount as i64));
        #[cfg(target_os = "windows")]
        {
            let size = get_small_icon_size();
            let rgba = render_badge_rgba_sized(amount, size);
            let _ = window.set_overlay_icon(Some(Image::new_owned(rgba, size as u32, size as u32)));
        }
    } else {
        let _ = window.set_badge_count(None);
        #[cfg(target_os = "windows")]
        {
            let _ = window.set_overlay_icon(None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        ensure_notif_id, get_badge_colors, mark_notif_window_closed, pending_store,
        render_badge_rgba, render_badge_rgba_sized, should_ignore_tray_blur_at,
        take_pending_notifications, NOTIF_READY,
    };
    use serde_json::json;
    use std::sync::atomic::Ordering;

    #[test]
    fn renders_crisp_badges_for_standard_dpi_sizes() {
        let (bg, fg) = get_badge_colors();
        for size in [16usize, 20, 24, 32] {
            for count in [1u32, 12, 150] {
                let rgba = render_badge_rgba_sized(count, size);
                assert_eq!(rgba.len(), size * size * 4);
                let has_circle = rgba.chunks_exact(4).any(|px| {
                    px[0].abs_diff(bg.0) <= 6
                        && px[1].abs_diff(bg.1) <= 6
                        && px[2].abs_diff(bg.2) <= 6
                        && px[3] >= 220
                });
                let has_digits = rgba.chunks_exact(4).any(|px| {
                    px[0].abs_diff(fg.0) <= 15
                        && px[1].abs_diff(fg.1) <= 15
                        && px[2].abs_diff(fg.2) <= 15
                        && px[3] >= 220
                });
                assert!(has_circle, "Expected accent circle pixels for count={count} size={size}");
                assert!(has_digits, "Expected crisp text digit pixels for count={count} size={size}");
                assert_eq!(rgba[3], 0, "Expected transparent corner outside circle for count={count} size={size}");
            }
        }
        let rgba_default = render_badge_rgba(5);
        assert_eq!(rgba_default.len(), 32 * 32 * 4);
    }

    #[test]
    fn pending_notif_queue_drains_and_marks_ready() {
        mark_notif_window_closed();
        assert!(!NOTIF_READY.load(Ordering::SeqCst));

        let mut p1 = json!({ "title": "Alice", "body": "Hi" });
        ensure_notif_id(&mut p1);
        assert!(p1["id"].as_str().unwrap().starts_with("notif-"));

        {
            let mut q = pending_store().lock().unwrap();
            q.clear();
            q.push(p1.clone());
        }

        let drained = take_pending_notifications();
        assert_eq!(drained.len(), 1);
        assert_eq!(drained[0]["id"], p1["id"]);
        assert!(NOTIF_READY.load(Ordering::SeqCst));
        assert!(take_pending_notifications().is_empty());

        mark_notif_window_closed();
        assert!(!NOTIF_READY.load(Ordering::SeqCst));
    }

    #[test]
    fn tray_blur_grace_respects_quitting_and_show_window_delay() {
        assert!(should_ignore_tray_blur_at(true, 10_000, 1_000));
        assert!(should_ignore_tray_blur_at(false, 1_100, 1_000));
        assert!(!should_ignore_tray_blur_at(false, 1_250, 1_000));
        assert!(!should_ignore_tray_blur_at(false, 1_050, 0));
    }
}
