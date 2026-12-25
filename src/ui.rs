//! Application state and monitoring coordination for the native host.
mod commands;
mod device_types;
mod host;
mod ignored_devices;
mod notifications;
#[cfg(test)]
#[path = "ui/tests.rs"]
mod observation_contract_tests;
mod protocol;
mod snapshot;
mod startup;
mod tray;
mod window;

pub use host::run;
use startup::{set_startup, startup_enabled};

use crate::{
    agent,
    battery::{self, Failure, Kind, ReadError, Reading, Source, Tracked},
    i18n, icon,
    monitor::{self, Command, Snapshot},
    notify,
    settings::{self, Settings, wide},
    updates,
};
use protocol::*;
use std::{
    cell::{Cell, RefCell, UnsafeCell},
    mem::{size_of, zeroed},
    os::windows::process::CommandExt,
    process::{Child, Command as ProcessCommand},
    ptr::{null, null_mut},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
        mpsc::{self, SyncSender},
    },
    thread,
    time::{Duration, Instant},
};
use windows_sys::{
    Win32::{
        Devices::HumanInterfaceDevice::HidD_GetHidGuid,
        Foundation::*,
        System::{DataExchange::COPYDATASTRUCT, LibraryLoader::*, Registry::*, Threading::*},
        UI::{Accessibility::*, HiDpi::*, Shell::*, WindowsAndMessaging::*},
    },
    core::GUID,
};
const TIMER_STALE: usize = 1;
const TIMER_EXIT: usize = 2;
const TIMER_UPDATE: usize = 3;
const TIMER_TOPOLOGY: usize = 4;
const TIMER_NOTICE: usize = 5;
struct App {
    host: HWND,
    icon: HICON,
    icon_key: String,
    guid: GUID,
    taskbar_message: u32,
    notification: HDEVNOTIFY,
    config: Settings,
    last: Option<(Reading, u64)>,
    devices: Vec<Tracked>,
    device_types: device_types::DeviceTypes,
    catalog: Vec<monitor::Candidate>,
    selected: Option<String>,
    error: Option<String>,
    notice_error: Option<String>,
    busy: bool,
    dark: bool,
    demo: bool,
    preview_theme: Option<String>,
    headless: bool,
    generation: Arc<AtomicU64>,
    latest: Arc<Mutex<Option<Snapshot>>>,
    tx: Option<SyncSender<Command>>,
    worker: Option<thread::JoinHandle<()>>,
    last_manual: Option<Instant>,
    dpi: u32,
    child: Option<Child>,
    compact_ui: bool,
    ui: HWND,
    page: u8,
    updates: updates::Controller,
    notice_queue: notify::OverlayQueue,
    directory: Option<crate::identity::Directory>,
    blocked_reminders: std::collections::BTreeSet<String>,
    endpoint_ids: std::collections::BTreeMap<String, Vec<String>>,
    controls: monitor::Controls,
}
pub fn error_box(error: &str) {
    // SAFETY: both strings are temporary wide buffers that live until MessageBoxW returns.
    unsafe {
        MessageBoxW(
            null_mut(),
            wide(error).as_ptr(),
            wide("PowerDock").as_ptr(),
            MB_OK | MB_ICONERROR,
        );
    }
}
fn copy_wide<const N: usize>(target: &mut [u16; N], value: &str) {
    target.fill(0);
    for (to, from) in target.iter_mut().take(N - 1).zip(value.encode_utf16()) {
        *to = from;
    }
}
fn theme_dark() -> bool {
    // SAFETY: registry key and value names are temporary wide strings; value and size are live locals.
    unsafe {
        let mut value = 1u32;
        let mut size = 4;
        RegGetValueW(
            HKEY_CURRENT_USER,
            wide("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize").as_ptr(),
            wide("SystemUsesLightTheme").as_ptr(),
            RRF_RT_REG_DWORD,
            null_mut(),
            (&mut value as *mut u32).cast(),
            &mut size,
        );
        value == 0
    }
}
fn high_contrast() -> bool {
    // SAFETY: info is a live local whose cbSize is set before the query.
    unsafe {
        let mut info: HIGHCONTRASTW = zeroed();
        info.cbSize = size_of::<HIGHCONTRASTW>() as u32;
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            info.cbSize,
            (&mut info as *mut HIGHCONTRASTW).cast(),
            0,
        );
        info.dwFlags & HCF_HIGHCONTRASTON != 0
    }
}
impl App {
    fn start_worker(&mut self) {
        let (tx, rx) = mpsc::sync_channel(4);
        self.tx = Some(tx.clone());
        let generation = self.generation.clone();
        let latest = self.latest.clone();
        let host = self.host as usize;
        self.controls.set_interval(self.config.interval_secs);
        self.worker = Some(monitor::spawn(
            rx,
            latest,
            generation,
            (host, WM_RESULT),
            self.controls.clone(),
            tx,
        ));
    }

    fn stop_worker(&mut self) {
        self.generation.store(u64::MAX, Ordering::Release);
        if let Some(tx) = self.tx.take() {
            let _ = tx.send(Command::Stop);
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
    fn refresh(&mut self, invalidate: bool) {
        if self.demo {
            return;
        }
        if self
            .last_manual
            .is_some_and(|time| time.elapsed() < Duration::from_secs(2))
            && !invalidate
        {
            return;
        }
        self.last_manual = Some(Instant::now());
        self.busy = true;
        if let Some(tx) = &self.tx {
            let _ = tx.try_send(Command::Refresh { invalidate });
        }
        self.publish_state();
    }
    fn refresh_device(&mut self, id: &str) -> bool {
        crate::diagnostics::record("device_refresh_requested", serde_json::json!({"id":id}));
        if self.demo
            || !self.devices.iter().any(|d| d.id == id)
            || self
                .last_manual
                .is_some_and(|time| time.elapsed() < Duration::from_secs(2))
        {
            return false;
        }
        if self.tx.as_ref().is_some_and(|tx| {
            tx.try_send(Command::RefreshDevice {
                ids: self
                    .endpoint_ids
                    .get(id)
                    .cloned()
                    .unwrap_or_else(|| vec![id.into()]),
            })
            .is_ok()
        }) {
            self.last_manual = Some(Instant::now());
            return true;
        }
        false
    }
    fn consume_result(&mut self) {
        let snapshot = self.latest.lock().ok().and_then(|slot| slot.clone());
        if let Some(mut snapshot) = snapshot {
            if snapshot.generation != self.generation.load(Ordering::Acquire) {
                return;
            }
            for sample in &mut snapshot.devices {
                if sample.session != 0
                    && !self
                        .controls
                        .accepts(&sample.id, sample.session, sample.reader_epoch)
                {
                    sample.result = Err(ReadError::from_status(
                        Failure::Cancelled,
                        "ReaderConfigChanged",
                    ));
                }
                if !self.config.providers.source(sample.source) {
                    sample.result = Err(ReadError::from_status(
                        Failure::Unsupported,
                        "ReaderDisabled",
                    ));
                }
            }
            let identities = crate::identity::reconcile(
                &mut self.directory,
                &mut self.config,
                &mut snapshot.devices,
                crate::identity::Directory::save,
                settings::save,
            );
            self.endpoint_ids = identities.endpoints;
            self.blocked_reminders = identities.blocked;
            if let Some(error) = identities.error {
                self.notice_error = Some(error);
            }
            // Strong aliases can collapse multiple endpoints. Prefer successful fresh
            // observations, retaining only one physical card before tracking state.
            battery::retain_preferred_samples(&mut snapshot.devices, settings::now());
            self.reconcile_device_types(
                &snapshot.devices,
                &identities.blocked_device_kinds,
                snapshot.identity_version(),
            );
            self.catalog = snapshot.catalog;
            self.busy = snapshot
                .devices
                .iter()
                .any(|d| d.result.as_ref().is_err_and(ReadError::is_pending));
            let previous = std::mem::take(&mut self.devices);
            self.devices = snapshot
                .devices
                .into_iter()
                .filter(|sample| !self.is_ignored_device(&sample.id))
                .map(|sample| {
                    let old = previous.iter().find(|d| d.id == sample.id);
                    Tracked::update(sample, old)
                })
                .collect();
            self.prune_identity_notices(&previous);
            for device in &self.devices {
                let summarize = |device: &Tracked| serde_json::json!({"id":device.id,"source":device.source,"connected":device.connection,"reading":device.last.as_ref().map(|(reading,_)|reading),"error":device.error,"error_code":device.error.as_ref().and_then(ReadError::reported_code)});
                let current = summarize(device);
                let old = previous
                    .iter()
                    .find(|old| old.id == device.id)
                    .map(summarize);
                if old.as_ref() != Some(&current) {
                    crate::diagnostics::record(
                        "device_state_changed",
                        serde_json::json!({"before":old,"after":current}),
                    );
                }
            }
            for device in previous
                .iter()
                .filter(|old| !self.devices.iter().any(|new| new.id == old.id))
            {
                crate::diagnostics::record("device_removed", serde_json::json!({"id":device.id}));
            }
            self.devices.sort_by(|a, b| a.id.cmp(&b.id));
            self.select_current();
            if self.devices.is_empty() {
                self.error = Some(snapshot.error.unwrap_or_else(|| {
                    if self.busy {
                        i18n::text("Status020")
                    } else {
                        i18n::text("Status039")
                    }
                }));
            }
            self.try_replay_notices();
            self.maybe_alert();
            if let Err(e) = self.update_tray(false) {
                settings::log_error(&e);
            }
            self.publish_state();
        }
    }
    fn select_current(&mut self) {
        self.selected = battery::lowest(&self.devices, self.selected.as_deref(), settings::now())
            .or_else(|| {
                battery::lowest_level(&self.devices, self.selected.as_deref(), settings::now())
            });
        let current = self.selected_device().map(|device| {
            (
                device.last.clone(),
                device.error.as_ref().map(ReadError::localized),
            )
        });
        let selected_missing = current.is_none();
        self.last = current.as_ref().and_then(|(last, _)| last.clone());
        self.error = current.and_then(|(_, error)| error);
        if selected_missing {
            self.error = Some(i18n::text("Status038"));
        }
    }
    fn selected_device(&self) -> Option<&Tracked> {
        let id = self.selected.as_deref()?;
        self.devices.iter().find(|device| device.id == id)
    }
    fn kind(&self) -> Kind {
        self.last.as_ref().map_or(Kind::Other, |(r, _)| r.kind)
    }
    fn device_name(&self) -> String {
        self.selected_device().map_or(
            if self.demo {
                i18n::text("PreviewMouse")
            } else {
                "PowerDock".into()
            },
            |d| d.name.clone(),
        )
    }
    fn source(&self) -> Source {
        self.selected_device()
            .map_or(Source::Unknown, |device| device.source)
    }
    fn fresh(&self) -> bool {
        self.selected_device().is_some_and(|device| {
            device
                .reading(settings::now())
                .and_then(Reading::percent)
                .is_some()
        })
    }
    fn number(&self) -> String {
        self.selected_device()
            .and_then(|d| d.reading(settings::now()))
            .map_or_else(
                || "--".into(),
                |r| {
                    r.percent()
                        .map_or_else(|| r.value.display(), |p| p.to_string())
                },
            )
    }
    fn status(&self) -> String {
        if self.demo {
            return i18n::text("PreviewStatus");
        }
        if let Some(error) = &self.error {
            return error.clone();
        }
        if let Some((r, _)) = &self.last {
            if !self
                .selected_device()
                .is_some_and(|d| d.reading(settings::now()).is_some())
            {
                return i18n::text("Status037");
            }
            return format!("{} · {}", i18n::power(r.power), i18n::source(self.source()));
        }
        i18n::text("Status021")
    }
    fn save(&mut self) {
        if !self.demo
            && let Err(e) = settings::save(&self.config)
        {
            self.notice_error = Some(rust_i18n::t!("SettingsSaveFailed", error = e).into_owned());
            settings::log_error(&e);
        }
    }
    fn command(&mut self, id: u16) {
        crate::diagnostics::record("ui_command", serde_json::json!({"id":id}));
        // SAFETY: ShellExecuteW receives temporary wide strings and the app-owned host window handle.
        unsafe {
            match id {
                DIAGNOSTICS_LOGS | DIAGNOSTICS_EXPORT => {
                    if self.demo {
                        return;
                    }
                    let result = if id == DIAGNOSTICS_LOGS {
                        std::fs::create_dir_all(crate::diagnostics::root())
                            .map(|_| crate::diagnostics::root())
                            .map_err(|e| e.to_string())
                    } else {
                        crate::diagnostics::export(None, self.state_snapshot(false))
                            .map(|path| path.parent().unwrap_or(&path).to_owned())
                    };
                    match result {
                        Ok(path) => {
                            ShellExecuteW(
                                self.host,
                                settings::wide("open").as_ptr(),
                                settings::wide(&path).as_ptr(),
                                std::ptr::null(),
                                std::ptr::null(),
                                SW_SHOWNORMAL,
                            );
                        }
                        Err(error) => {
                            settings::log_error(&error);
                            self.notice_error = Some(error);
                            self.publish_state();
                        }
                    }
                }
                UPDATE_CHECK | UPDATE_DOWNLOAD => {
                    let _ = self.agent_command(agent::Operation::UpdateCheck {
                        download: id == UPDATE_DOWNLOAD,
                    });
                }
                UPDATE_APPLY => {
                    let _ = self.agent_command(agent::Operation::UpdateApply {});
                }

                REFRESH => {
                    self.refresh(false);
                }
                EXIT => {
                    PostQuitMessage(0);
                }
                TEST_NOTICE => {
                    let _ = self.agent_command(agent::Operation::NotificationTest {});
                }
                _ => {}
            }
            self.publish_state();
        }
    }
}
