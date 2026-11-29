#[cfg(target_os = "windows")]
mod imp {
    use std::io::{BufRead, BufReader, Write};
    use std::os::windows::process::CommandExt;
    use std::path::PathBuf;
    use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
    use std::sync::{Mutex, OnceLock};

    use serde_json::Value;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const EMBEDDED_SMTC_PS1: &str = include_str!("../../../client/electron/system-media.ps1");

    fn closed_state() -> Value {
        serde_json::json!({
            "active": false,
            "title": "",
            "artist": "",
            "album": "",
            "app": "",
            "status": "Closed",
            "position": 0,
            "duration": 0,
            "thumbnail": ""
        })
    }

    fn resolve_script_path() -> Option<PathBuf> {
        let fallback_dir = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .map(|p| p.join("org.ethernet.desktop"))
            .unwrap_or_else(std::env::temp_dir);
        let _ = std::fs::create_dir_all(&fallback_dir);
        if std::fs::symlink_metadata(&fallback_dir)
            .map(|m| m.file_type().is_symlink())
            .unwrap_or(false)
        {
            return None;
        }
        let fallback = fallback_dir.join("ethernet-system-media.ps1");
        if let Ok(meta) = std::fs::symlink_metadata(&fallback) {
            if meta.file_type().is_symlink() {
                return None;
            }
        }
        let expected = if EMBEDDED_SMTC_PS1.starts_with('\u{feff}') {
            EMBEDDED_SMTC_PS1.to_string()
        } else {
            format!("\u{feff}{}", EMBEDDED_SMTC_PS1)
        };
        let needs_write = !fallback.exists()
            || std::fs::read(&fallback)
                .map(|b| b != expected.as_bytes())
                .unwrap_or(true);
        if needs_write {
            std::fs::write(&fallback, expected.as_bytes()).ok()?;
        }
        Some(fallback)
    }

    struct Worker {
        child: Child,
        stdin: ChildStdin,
        stdout: BufReader<ChildStdout>,
        last_state: Value,
    }

    impl Worker {
        fn spawn() -> Option<Self> {
            let script = resolve_script_path()?;
            let ps_bin = crate::security::system_windows_binary(r"WindowsPowerShell\v1.0\powershell.exe");
            let mut child = Command::new(ps_bin)
                .args([
                    "-NoProfile",
                    "-NoLogo",
                    "-NonInteractive",
                    "-ExecutionPolicy",
                    "Bypass",
                    "-File",
                ])
                .arg(&script)
                .creation_flags(CREATE_NO_WINDOW)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .ok()?;

            let stdin = child.stdin.take()?;
            let stdout_raw = child.stdout.take()?;
            let mut stdout = BufReader::new(stdout_raw);

            let mut ready_line = String::new();
            for _ in 0..8 {
                ready_line.clear();
                if stdout.read_line(&mut ready_line).ok()? == 0 {
                    let _ = child.kill();
                    return None;
                }
                if ready_line.trim() == "READY" {
                    return Some(Self {
                        child,
                        stdin,
                        stdout,
                        last_state: closed_state(),
                    });
                }
            }
            let _ = child.kill();
            None
        }

        fn send(&mut self, payload: &Value) -> Option<Value> {
            let line = serde_json::to_string(payload).ok()?;
            self.stdin.write_all(line.as_bytes()).ok()?;
            self.stdin.write_all(b"\n").ok()?;
            self.stdin.flush().ok()?;

            let mut resp = String::new();
            if self.stdout.read_line(&mut resp).ok()? == 0 {
                return None;
            }
            let trimmed = resp.trim();
            if let Ok(val) = serde_json::from_str::<Value>(trimmed) {
                if val.get("active").is_some() {
                    self.last_state = val.clone();
                }
                return Some(val);
            }
            Some(self.last_state.clone())
        }
    }

    impl Drop for Worker {
        fn drop(&mut self) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }

    static WORKER: OnceLock<Mutex<Option<Worker>>> = OnceLock::new();

    fn execute(payload: Value) -> Value {
        let mutex = WORKER.get_or_init(|| Mutex::new(None));
        let Ok(mut guard) = mutex.lock() else {
            return closed_state();
        };

        if guard.is_none() {
            *guard = Worker::spawn();
        }
        if let Some(worker) = guard.as_mut() {
            if let Some(res) = worker.send(&payload) {
                return res;
            }
        }

        // Respawn once if worker exited
        *guard = Worker::spawn();
        if let Some(worker) = guard.as_mut() {
            if let Some(res) = worker.send(&payload) {
                return res;
            }
        }

        closed_state()
    }

    pub fn get_state() -> Value {
        execute(serde_json::json!({ "cmd": "poll" }))
    }

    pub fn control(action: &str, value: Option<&Value>) -> Value {
        let payload = if action == "seek" {
            serde_json::json!({
                "cmd": "seek",
                "pos": value.cloned().unwrap_or(serde_json::json!(0))
            })
        } else {
            serde_json::json!({ "cmd": action })
        };
        execute(payload)
    }
}

#[cfg(not(target_os = "windows"))]
mod imp {
    use serde_json::Value;

    pub fn get_state() -> Value {
        serde_json::json!({
            "active": false,
            "title": "",
            "artist": "",
            "album": "",
            "app": "",
            "status": "Closed",
            "position": 0,
            "duration": 0,
            "thumbnail": ""
        })
    }

    pub fn control(_action: &str, _value: Option<&Value>) -> Value {
        get_state()
    }
}

pub fn get_system_state() -> serde_json::Value {
    imp::get_state()
}

pub fn control_system(action: &str, value: Option<&serde_json::Value>) -> serde_json::Value {
    imp::control(action, value)
}
