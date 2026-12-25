mod app_log;
mod capture_bridge;
pub mod cli;
mod commands;
mod doc2docx;
mod docx_template;
mod error;
mod external;
mod ffmpeg;
mod image_paddler;
mod markdown;
mod operations;
mod pdf;
mod services;
mod sort_utils;
mod template_history;
mod updater;
mod util;

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::Emitter;

/// Registry of active subprocess PIDs for cancellation support.
/// Frontend can call `cancel_operation` to kill a subprocess by its operation ID.
#[derive(Default)]
pub struct SubprocessRegistry {
    /// Map from operation ID (e.g. "merge_pdfs:42") to subprocess PID.
    pids: Mutex<HashMap<String, u32>>,
}

impl SubprocessRegistry {
    pub fn new() -> Self {
        Self {
            pids: Mutex::new(HashMap::new()),
        }
    }

    /// Register a subprocess PID under the given operation ID.
    pub fn register(&self, operation_id: &str, pid: u32) {
        if let Ok(mut map) = self.pids.lock() {
            map.insert(operation_id.to_string(), pid);
        }
    }

    /// Unregister a subprocess (call when operation completes normally).
    pub fn unregister(&self, operation_id: &str) {
        if let Ok(mut map) = self.pids.lock() {
            map.remove(operation_id);
        }
    }

    /// Kill subprocess(es) matching an operation ID (exact or `"{operation_id}:{pid}"`).
    /// Returns true if at least one process was found and killed.
    pub fn cancel(&self, operation_id: &str) -> bool {
        let prefix = format!("{operation_id}:");
        let pids: Vec<u32> = {
            if let Ok(mut map) = self.pids.lock() {
                let keys: Vec<String> = map
                    .keys()
                    .filter(|k| *k == operation_id || k.starts_with(&prefix))
                    .cloned()
                    .collect();
                keys.into_iter().filter_map(|k| map.remove(&k)).collect()
            } else {
                return false;
            }
        };
        if pids.is_empty() {
            return false;
        }
        for pid in pids {
            kill_pid(pid);
        }
        true
    }


    pub fn has_active(&self) -> bool {
        self.pids.lock().map(|map| !map.is_empty()).unwrap_or(false)
    }

    pub fn list_active(&self) -> Vec<(String, u32)> {
        if let Ok(map) = self.pids.lock() {
            map.iter().map(|(k, v)| (k.clone(), *v)).collect()
        } else {
            Vec::new()
        }
    }

    /// Spawn a command, register its PID, wait for completion while polling cancellation
    /// and draining bounded stdout/stderr, then unregister.
    pub fn spawn_and_wait(
        &self,
        operation_id: &str,
        mut cmd: std::process::Command,
    ) -> std::io::Result<std::process::Output> {
        let mut child = cmd
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()?;
        let pid = child.id();
        let registration_id = format!("{operation_id}:{pid}");
        self.register(&registration_id, pid);

        let stdout_handle = child
            .stdout
            .take()
            .map(crate::external::spawn_bounded_output_reader);
        let stderr_handle = child
            .stderr
            .take()
            .map(crate::external::spawn_bounded_output_reader);

        let status = loop {
            if crate::operations::check_current_cancelled().is_err() {
                let _ = child.kill();
                let _ = child.wait();
                self.unregister(&registration_id);
                let _ = crate::external::finish_bounded_output_reader(stdout_handle);
                let _ = crate::external::finish_bounded_output_reader(stderr_handle);
                return Err(std::io::Error::new(
                    std::io::ErrorKind::Interrupted,
                    "操作已取消",
                ));
            }
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) => std::thread::sleep(std::time::Duration::from_millis(30)),
                Err(err) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    self.unregister(&registration_id);
                    let _ = crate::external::finish_bounded_output_reader(stdout_handle);
                    let _ = crate::external::finish_bounded_output_reader(stderr_handle);
                    return Err(err);
                }
            }
        };

        self.unregister(&registration_id);
        let stdout = crate::external::finish_bounded_output_reader(stdout_handle);
        let stderr = crate::external::finish_bounded_output_reader(stderr_handle);
        Ok(std::process::Output {
            status,
            stdout,
            stderr,
        })
    }

    /// Kill all registered subprocesses (for app shutdown cleanup).
    pub fn cancel_all(&self) {
        let pids: Vec<u32> = if let Ok(mut map) = self.pids.lock() {
            map.drain().map(|(_, pid)| pid).collect()
        } else {
            return;
        };
        for pid in pids {
            kill_pid(pid);
        }
    }
}

/// Kill a process by PID. SIGTERM first (graceful), SIGKILL after 2s if still alive.
fn kill_pid(pid: u32) {
    if pid == 0 || pid > i32::MAX as u32 {
        return;
    }
    #[cfg(unix)]
    {
        let pid_str = pid.to_string();
        let _ = std::process::Command::new("kill")
            .args(["-TERM", &pid_str])
            .output();

        let start = std::time::Instant::now();
        let timeout = std::time::Duration::from_secs(2);
        while start.elapsed() < timeout {
            if let Ok(out) = std::process::Command::new("kill")
                .args(["-0", &pid_str])
                .output()
            {
                if !out.status.success() {
                    return; // Process has exited
                }
            } else {
                break;
            }
            // Treat POSIX zombies (state 'Z') as already terminated so we don't stall for 2s.
            if let Ok(ps_out) = std::process::Command::new("ps")
                .args(["-o", "stat=", "-p", &pid_str])
                .output()
            {
                let stat = String::from_utf8_lossy(&ps_out.stdout);
                if stat.trim().is_empty() || stat.trim().starts_with('Z') {
                    return;
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(80));
        }

        let _ = std::process::Command::new("kill")
            .args(["-KILL", &pid_str])
            .output();
    }
    #[cfg(windows)]
    {
        let _ = crate::external::hidden_command("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .output();
    }
}

/// Global app handle for emitting events from non-command contexts.
static APP_HANDLE: std::sync::OnceLock<tauri::AppHandle> = std::sync::OnceLock::new();

/// Global subprocess registry for cancellation support.
/// Set once during app initialization; qpdf/ffmpeg can access it without Tauri state.
static SUBPROCESS_REGISTRY: std::sync::OnceLock<Arc<SubprocessRegistry>> =
    std::sync::OnceLock::new();

/// Coordinates the asynchronous close confirmation shown by the frontend.
/// Every native close request is intercepted once; the confirmed retry is
/// allowed through without prompting again.
#[derive(Default)]
pub struct CloseRequestState {
    allow_next_close: AtomicBool,
    handler_ready: AtomicBool,
}

impl CloseRequestState {
    pub fn allow_next_close(&self) {
        self.allow_next_close.store(true, Ordering::SeqCst);
    }

    pub fn take_allowed_close(&self) -> bool {
        self.allow_next_close.swap(false, Ordering::SeqCst)
    }

    pub fn mark_handler_ready(&self) {
        self.handler_ready.store(true, Ordering::SeqCst);
    }

    pub fn is_handler_ready(&self) -> bool {
        self.handler_ready.load(Ordering::SeqCst)
    }
}

pub fn get_subprocess_registry() -> Option<&'static Arc<SubprocessRegistry>> {
    SUBPROCESS_REGISTRY.get()
}

pub fn get_app_handle() -> Option<&'static tauri::AppHandle> {
    APP_HANDLE.get()
}

/// Shared state for long-running conversion operations.
/// When a COM conversion times out, the backend sets `timed_out` and waits for
/// the frontend to respond via `respond_conversion_timeout`.
pub struct ConversionState {
    /// Set to true when the conversion has timed out and is waiting for user response.
    pub timed_out: AtomicBool,
    /// User response: 0 = waiting, 1 = continue, 2 = cancel.
    /// MDG-001: 改用 Condvar 替代忙等待轮询。
    response: std::sync::Mutex<u8>,
    response_cvar: std::sync::Condvar,
}

impl ConversionState {
    pub fn new() -> Self {
        Self {
            timed_out: AtomicBool::new(false),
            response: std::sync::Mutex::new(0),
            response_cvar: std::sync::Condvar::new(),
        }
    }

    pub fn reset(&self) {
        self.timed_out.store(false, Ordering::SeqCst);
        *self.response.lock().unwrap_or_else(|e| e.into_inner()) = 0;
    }

    /// 设置用户响应并通知等待线程。
    pub fn set_response(&self, value: u8) {
        let mut state = self.response.lock().unwrap_or_else(|e| e.into_inner());
        *state = value;
        self.response_cvar.notify_all();
    }

    /// Called by backend: signal timeout and wait for user response.
    /// Returns true if user chose to continue, false if cancel.
    /// MDG-001: 使用 Condvar 阻塞等待，不再忙等待轮询。
    pub fn wait_for_user_response(&self, app: &tauri::AppHandle) -> bool {
        let mut state = self.response.lock().unwrap_or_else(|e| e.into_inner());
        *state = 0;
        self.timed_out.store(true, Ordering::SeqCst);

        // Emit event to frontend while holding state lock so a concurrent cancel response
        // cannot be clobbered by `*state = 0`.
        let _ = app.emit("docsy-conversion-timeout", ());

        while *state == 0 {
            if crate::operations::check_current_cancelled().is_err() {
                *state = 2;
                break;
            }
            let (guard, _) = self
                .response_cvar
                .wait_timeout(state, std::time::Duration::from_millis(200))
                .unwrap_or_else(|e| e.into_inner());
            state = guard;
        }
        self.timed_out.store(false, Ordering::SeqCst);
        *state == 1 // true = continue, false = cancel
    }
}

impl Default for ConversionState {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    app_log::install_panic_hook();
    app_log::init();

    // Clean the previous WebKit NetworkCache without delaying the first window.
    // PDF.js workers can otherwise accumulate hundreds of megabytes across
    // sessions, but cache cleanup is not on the application critical path.
    std::thread::spawn(cleanup_webkit_cache);

    let conversion_state = Arc::new(ConversionState::new());
    let subprocess_registry = Arc::new(SubprocessRegistry::new());
    let operation_manager = Arc::new(operations::OperationManager::new());
    let close_request_state = Arc::new(CloseRequestState::default());
    let operation_manager_for_setup = operation_manager.clone();
    let operation_manager_for_close = operation_manager.clone();
    let operation_manager_for_exit = operation_manager.clone();
    let subprocess_registry_for_close = subprocess_registry.clone();
    let subprocess_registry_for_exit = subprocess_registry.clone();
    let conversion_state_for_exit = conversion_state.clone();
    let close_request_state_for_event = close_request_state.clone();
    let _ = SUBPROCESS_REGISTRY.set(subprocess_registry.clone());

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(conversion_state)
        .manage(subprocess_registry)
        .manage(operation_manager)
        .manage(close_request_state)
        .on_window_event(move |window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                if close_request_state_for_event.take_allowed_close() {
                    return;
                }

                let backend_active = !operation_manager_for_close.list_active().is_empty()
                    || subprocess_registry_for_close.has_active();
                if !close_request_state_for_event.is_handler_ready() && !backend_active {
                    // Frontend never finished registering its close handler and no backend task is active;
                    // allow native close so a failed webview boot can never trap the window open.
                    return;
                }

                api.prevent_close();
                let _ = window.emit(
                    "docsy-close-requested",
                    serde_json::json!({ "backendActive": backend_active }),
                );
            }
        })
        .setup(move |app| {
            let _ = APP_HANDLE.set(app.handle().clone());
            operation_manager_for_setup.set_app_handle(app.handle().clone());
            capture_bridge::start(app.handle().clone());
            Ok(())
        })
        .invoke_handler(commands::build_handler())
        .build(tauri::generate_context!())
        .expect("error while building tauri application");

    app.run(move |_app_handle, event| {
        if let tauri::RunEvent::Exit = event {
            operation_manager_for_exit.cancel_all();
            conversion_state_for_exit.set_response(2);
            subprocess_registry_for_exit.cancel_all();
        }
    });
}

fn cleanup_webkit_cache() {
    let Some(base_cache) = dirs::cache_dir()
        .or_else(|| dirs::home_dir().map(|p| p.join("Library").join("Caches")))
    else {
        return;
    };
    for bundle in ["com.only.docsy", "com.only.docsy.diagnostic", "docsy"] {
        let cache_dir = base_cache.join(bundle).join("WebKit").join("NetworkCache");
        if cache_dir.exists() {
            let _ = std::fs::remove_dir_all(&cache_dir);
        }
    }
}

#[cfg(test)]
mod close_request_tests {
    use super::*;

    #[test]
    fn confirmed_close_is_consumed_once() {
        let state = CloseRequestState::default();
        assert!(!state.take_allowed_close());
        state.allow_next_close();
        assert!(state.take_allowed_close());
        assert!(!state.take_allowed_close());
    }

    #[test]
    fn subprocess_registry_reports_active_work() {
        let registry = SubprocessRegistry::new();
        assert!(!registry.has_active());
        registry.register("test", 42);
        assert!(registry.has_active());
        registry.unregister("test");
        assert!(!registry.has_active());
    }

    #[test]
    #[cfg(unix)]
    fn registered_subprocess_captures_output() {
        let registry = SubprocessRegistry::new();
        let mut command = std::process::Command::new("sh");
        command.args(["-c", "printf '7'; printf 'diagnostic' >&2"]);
        let output = registry.spawn_and_wait("capture", command).unwrap();
        assert!(output.status.success());
        assert_eq!(output.stdout, b"7");
        assert_eq!(output.stderr, b"diagnostic");
        assert!(!registry.has_active());
    }

    #[test]
    #[cfg(unix)]
    fn cancel_matches_pid_suffixed_registrations() {
        let registry = Arc::new(SubprocessRegistry::new());
        let worker_registry = Arc::clone(&registry);
        let handle = std::thread::spawn(move || {
            let mut command = std::process::Command::new("sh");
            command.args(["-c", "sleep 5"]);
            worker_registry.spawn_and_wait("test_op", command)
        });

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        while !registry.has_active() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(registry.has_active());
        assert!(!registry.cancel("test"));
        assert!(registry.cancel("test_op"));
        assert!(!registry.has_active());

        let result = handle.join().unwrap().unwrap();
        assert!(!result.status.success());
    }
}

#[cfg(test)]
mod review_probe;
