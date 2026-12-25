//! Frontend process ownership, identity checks and bounded state delivery.
use super::*;

pub(super) fn needs_open_refresh(devices: &[battery::Tracked], now: u64) -> bool {
    devices.is_empty()
        || !devices
            .iter()
            .any(|device| device.last_known(now).is_some())
}

pub(super) fn replaces_compact_ui(compact_ui: bool, page: u8) -> bool {
    compact_ui && page != 3
}

impl App {
    pub(super) fn valid_ui(&self, window: HWND) -> bool {
        // SAFETY: window is an HWND provided by the app and the queries do not transfer ownership.
        unsafe {
            if window.is_null() || IsWindow(window) == 0 {
                return false;
            }
            let mut pid = 0;
            GetWindowThreadProcessId(window, &mut pid);
            self.child.as_ref().is_some_and(|child| child.id() == pid)
        }
    }
    pub(super) fn reap_ui(&mut self) {
        let result = self
            .child
            .as_mut()
            .and_then(|child| match child.try_wait() {
                Ok(Some(status)) => Some((child.id(), status)),
                _ => None,
            });
        if let Some((pid, status)) = result {
            crate::diagnostics::record(
                "window_process_exited",
                serde_json::json!({"child_pid":pid,"exit_code":status.code(),"success":status.success()}),
            );
            if !status.success() {
                settings::log_error(&format!("Native UI exited: {status}"));
            }
            self.child = None;
            self.compact_ui = false;
            self.ui = null_mut();
        }
    }
    pub(super) fn open_ui(&mut self, page: u8) {
        if self.headless {
            return;
        }
        // SAFETY: the child process and window handles are owned by App and only existing handles are passed.
        unsafe {
            // Tray activation is a user action. Delegate foreground permission only
            // to our own UI process; never relax the global foreground-lock policy.
            if page < 2 || self.child.is_none() {
                SetForegroundWindow(self.host);
            }
            self.page = page;
            self.reap_ui();
            if replaces_compact_ui(self.compact_ui, page) {
                self.close_ui();
            }
            if needs_open_refresh(&self.devices, settings::now()) {
                self.refresh(false);
            }
            if self.child.is_some() {
                if self.valid_ui(self.ui) {
                    if let Some(child) = &self.child {
                        AllowSetForegroundWindow(child.id());
                    }
                    self.send_ui_page(page);
                    if page < 2 {
                        SetForegroundWindow(self.ui);
                    }
                }
                return;
            }
            let result = (|| {
                let exe = std::env::current_exe()
                    .map_err(|error| error.to_string())?
                    .parent()
                    .ok_or_else(|| i18n::text("ProgramDirectoryUnavailable"))?
                    .join(crate::constants::UI_EXECUTABLE);
                if !exe.is_file() {
                    return Err(i18n::text("Status125"));
                }
                let mut command = ProcessCommand::new(&exe);
                let anchor = self.tray_anchor();
                command.args([
                    "--host",
                    &(self.host as usize).to_string(),
                    "--parent",
                    &std::process::id().to_string(),
                    "--page",
                    match page {
                        0 => "battery",
                        2 => "tray",
                        3 => "compact",
                        _ => "settings",
                    },
                ]);
                command.args([
                    "--anchor",
                    &anchor.left.to_string(),
                    &anchor.top.to_string(),
                    &anchor.right.to_string(),
                    &anchor.bottom.to_string(),
                ]);
                if self.demo {
                    command.arg("--preview");
                    if let Some(theme) = &self.preview_theme {
                        command.args(["--theme", theme]);
                    }
                }
                crate::diagnostics::prepare_child(&mut command, self.demo);
                command
                    .creation_flags(CREATE_NO_WINDOW)
                    .spawn()
                    .map_err(|e| rust_i18n::t!("UiOpenFailed", error = e).into_owned())
            })();
            match result {
                Ok(mut child) => {
                    crate::diagnostics::attach_child(&mut child, "window");
                    AllowSetForegroundWindow(child.id());
                    self.child = Some(child);
                    self.compact_ui = page == 3;
                }
                Err(error) => {
                    settings::log_error(&error);
                    error_box(&error);
                }
            }
        }
    }
    pub(super) fn send_ui_page(&self, page: u8) {
        // Refresh the icon location on every activation, including a reused UI process.
        let anchor = self.tray_anchor();
        let bytes: Vec<_> = [anchor.left, anchor.top, anchor.right, anchor.bottom]
            .into_iter()
            .flat_map(i32::to_le_bytes)
            .collect();
        self.send_state_packet(TRAY_ANCHOR, &bytes, 200);
        // SAFETY: callers validated that ui is the window belonging to our current child.
        unsafe {
            PostMessageW(self.ui, WM_UI_PAGE, usize::from(page), 0);
        }
    }
    pub(super) fn close_ui(&mut self) {
        // SAFETY: valid_ui checked that the handle belongs to the current child before posting.
        unsafe {
            if self.valid_ui(self.ui) {
                PostMessageW(self.ui, WM_CLOSE, 0, 0);
            }
        }
        if let Some(child) = self.child.as_mut() {
            let deadline = Instant::now() + Duration::from_secs(2);
            while child.try_wait().is_ok_and(|s| s.is_none()) && Instant::now() < deadline {
                thread::sleep(Duration::from_millis(20));
            }
            if child.try_wait().is_ok_and(|s| s.is_none()) {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
        self.child = None;
        self.compact_ui = false;
        self.ui = null_mut();
    }
    pub(super) fn publish_state(&mut self) {
        if !self.valid_ui(self.ui) {
            return;
        }
        let state = self.state_snapshot(false).to_string();
        if state.len() > UI_SNAPSHOT_BYTES {
            settings::log_error(&i18n::text("UiStateTooLarge"));
            return;
        }
        let deadline = Instant::now() + Duration::from_millis(200);
        let chunks = state.as_bytes().chunks(agent::MAX_BYTES);
        let count = chunks.len();
        for (index, chunk) in chunks.enumerate() {
            let tag = match (index == 0, index + 1 == count) {
                (true, true) => STATE_SINGLE,
                (true, false) => STATE_START,
                (false, true) => STATE_END,
                (false, false) => STATE_MORE,
            };
            let timeout = deadline
                .saturating_duration_since(Instant::now())
                .as_millis();
            if timeout == 0 || !self.send_state_packet(tag, chunk, timeout as u32) {
                break;
            }
        }
    }

    fn send_state_packet(&self, tag: usize, bytes: &[u8], timeout: u32) -> bool {
        // A stalled UI must not hold up battery monitoring or tray interaction.
        crate::agent::send_copy_data(
            self.ui,
            self.host,
            tag,
            bytes,
            SMTO_ABORTIFHUNG | SMTO_BLOCK,
            timeout,
        )
        .is_some_and(|result| result != 0)
    }
}
