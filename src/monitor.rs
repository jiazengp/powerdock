//! Monitoring coordinator: discoveries become bounded, independently cancellable actors.
mod control;
mod discovery;
mod reader;
#[cfg(test)]
pub(crate) mod slot_acceptance;
#[cfg(test)]
#[path = "monitor/tests.rs"]
mod topology_tests;
mod worker;

pub use control::Controls;
use control::{Gate, Registration};
pub use discovery::Candidate;
use discovery::{Discovery, HidTopology, Target, discover_with};
use worker::Worker;

pub const MAX_PARALLEL_QUERIES: usize = 4;

use crate::{
    adapters::{
        device, gatt, hid_standard, hidpp, local_hid, mchose, steelseries, system, vendor_status,
    },
    battery::{self, Failure, Kind, ReadError, Sample, Source},
    identity::Evidence,
    settings,
};
use std::{
    collections::BTreeSet,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{self, Receiver, SyncSender},
    },
    thread,
    time::Duration,
};
use windows_sys::Win32::{Foundation::HWND, UI::WindowsAndMessaging::PostMessageW};

pub enum Command {
    DiscoveryChanged,
    Configure,
    Refresh { invalidate: bool },
    RefreshDevice { ids: Vec<String> },
    TopologyChanged { interfaces: Vec<String> },
    Stop,
}
#[derive(Clone)]
pub struct Snapshot {
    pub generation: u64,
    pub identity_revision: u64,
    pub devices: Vec<Sample>,
    pub catalog: Vec<Candidate>,
    pub error: Option<String>,
}

impl Snapshot {
    pub fn identity_version(&self) -> (u64, u64) {
        (self.generation, self.identity_revision)
    }

    pub(crate) fn update_sample(&mut self, sample: Sample) {
        if let Some(entry) = self.devices.iter_mut().find(|entry| entry.id == sample.id) {
            if entry.session != sample.session
                || entry.identity != sample.identity
                || entry.identity_endpoint != sample.identity_endpoint
            {
                self.identity_revision += 1;
            }
            *entry = sample;
        }
    }

    fn reconcile(&mut self, targets: &[Target], policy: &settings::ProviderPreferences) {
        self.error = None;
        let ids: Vec<_> = targets.iter().map(Target::id).collect();
        let old_len = self.devices.len();
        self.devices.retain(|sample| ids.contains(&sample.id));
        let mut changed = self.devices.len() != old_len;
        for target in targets {
            if !self.devices.iter().any(|sample| sample.id == target.id()) {
                self.devices.push(target.sample_for(policy));
                changed = true;
            }
        }
        if changed {
            self.identity_revision += 1;
        }
        self.devices.sort_by(|a, b| a.id.cmp(&b.id));
    }
}

pub fn list() -> Result<Vec<Sample>, String> {
    let policy = settings::ProviderPreferences::default();
    Ok(discover_with(&policy, None)?
        .targets
        .iter()
        .map(|target| target.sample_for(&policy))
        .collect())
}

type Latest = Arc<Mutex<Option<Snapshot>>>;
#[derive(Clone)]
struct Publisher {
    latest: Latest,
    generation: Arc<AtomicU64>,
    host: usize,
    message: u32,
}
impl Publisher {
    fn change(&self, expected: u64, update: impl FnOnce(&mut Snapshot)) {
        if self.generation.load(Ordering::Acquire) != expected {
            return;
        }
        if let Ok(mut slot) = self.latest.lock() {
            if self.generation.load(Ordering::Acquire) != expected {
                return;
            }
            let snapshot = slot.get_or_insert_with(|| Snapshot {
                generation: expected,
                identity_revision: 0,
                devices: Vec::new(),
                catalog: Vec::new(),
                error: None,
            });
            if snapshot.generation != expected {
                *snapshot = Snapshot {
                    generation: expected,
                    identity_revision: 0,
                    devices: Vec::new(),
                    catalog: Vec::new(),
                    error: None,
                };
            }
            update(snapshot);
        }
        if self.host != 0 {
            // SAFETY: self.host was captured as a live HWND and PostMessageW only queues a message.
            unsafe {
                PostMessageW(self.host as HWND, self.message, 0, 0);
            }
        }
    }
}
fn next_poll(error: Option<Failure>, interval: u64, failures: u64, subscribed: bool) -> u64 {
    match error {
        Some(error) if error.soft() => interval.min(30),
        Some(Failure::AccessDenied | Failure::Unsupported) => 300,
        Some(_) => interval.max(60).saturating_mul(failures.max(1)).min(300),
        None if subscribed => 300,
        None => interval,
    }
    .min(300)
}
#[derive(Default)]
struct Batch {
    refresh: bool,
    invalidate: bool,
    configure: bool,
    discovery: bool,
    stop: bool,
    requested: Vec<String>,
    topology: Option<Vec<String>>,
}
impl Batch {
    fn collect(first: Option<Command>, rx: &Receiver<Command>) -> Self {
        let mut batch = Self::default();
        for command in first.into_iter().chain(rx.try_iter()) {
            match command {
                Command::Stop => batch.stop = true,
                Command::Configure => batch.configure = true,
                Command::DiscoveryChanged => batch.discovery = true,
                Command::RefreshDevice { ids } => batch.requested.extend(ids),
                Command::TopologyChanged { interfaces } => {
                    batch
                        .topology
                        .get_or_insert_with(Vec::new)
                        .extend(interfaces);
                }
                Command::Refresh { invalidate } => {
                    batch.refresh = true;
                    batch.invalidate |= invalidate;
                }
            }
        }
        batch
    }
    fn needs_discovery(&self) -> bool {
        self.configure || self.refresh || self.invalidate || self.topology.is_some()
    }
}
fn windows_peripheral(target: &Target) -> Option<&system::Peripheral> {
    match target {
        Target::Windows(p) => Some(p),
        Target::Local(t) => t.windows.as_ref(),
        Target::Hidpp(t) => t.windows.as_ref(),
        Target::SteelSeries(t) => t.windows.as_ref(),
        Target::Keyboard(t) => t.windows.as_ref(),
        _ => None,
    }
}
fn metadata_wake(target: &Target, containers: &Option<Vec<String>>) -> bool {
    windows_peripheral(target).is_some_and(|p| {
        containers
            .as_ref()
            .is_none_or(|ids| p.container.as_ref().is_some_and(|c| ids.contains(c)))
    })
}
fn connection_peer(target: &Target) -> bool {
    target.kind() != Kind::Other && !matches!(target, Target::Windows(p) if !p.connected_hint)
}
fn connection_changed_for(target: &Target, kinds: &[Kind]) -> bool {
    connection_peer(target) && kinds.contains(&target.kind())
}
fn changed_connection_kinds(
    previous: &[&Target],
    current: &[Target],
    interfaces: &[String],
    previous_hid: Option<&HidTopology>,
    current_hid: Option<&HidTopology>,
) -> Vec<Kind> {
    // An always-present receiver may have a different radio connection after
    // a wired or Bluetooth route changes. Wake peers by kind, with no identity merge.
    let mut kinds = Vec::new();
    for target in previous
        .iter()
        .copied()
        .chain(current.iter())
        .filter(|t| connection_peer(t))
    {
        let existed = previous.iter().any(|old| target.same_connection(old));
        let exists = current.iter().any(|new| target.same_connection(new));
        let kind = target.kind();
        if (existed != exists || target.matches_interface(interfaces)) && !kinds.contains(&kind) {
            kinds.push(kind);
        }
    }
    // HID presence is useful even when no battery reader was admitted for the interface.
    let changed_paths: BTreeSet<_> = interfaces
        .iter()
        .map(|path| path.to_ascii_lowercase())
        .collect();
    for (topology, other) in [(previous_hid, current_hid), (current_hid, previous_hid)] {
        for (path, classes) in topology.into_iter().flatten() {
            if changed_paths.contains(path)
                || other.is_some_and(|old| old.get(path) != Some(classes))
            {
                for &kind in classes {
                    if !kinds.contains(&kind) {
                        kinds.push(kind);
                    }
                }
            }
        }
    }
    kinds
}

fn reconcile_workers(
    workers: &mut Vec<Worker>,
    targets: &[Target],
    interfaces: &[String],
    configuration_only: bool,
    controls: &Controls,
) {
    workers.retain_mut(|worker| {
        if worker.target.matches_interface(interfaces) {
            return false;
        }
        if targets.contains(&worker.target) {
            return true;
        }
        // Changing readers does not replace a still-present keyboard interface.
        configuration_only
            && targets
                .iter()
                .find(|target| worker.target.same_keyboard_interface(target))
                .is_some_and(|target| worker.update_target(target, controls))
    });
}

struct ScanClock {
    repair: std::time::Instant,
    topology: Option<std::time::Instant>,
}
impl ScanClock {
    fn new(now: std::time::Instant) -> Self {
        Self {
            repair: now,
            topology: None,
        }
    }
    fn event(&mut self, now: std::time::Instant) {
        self.topology
            .get_or_insert(now + Duration::from_millis(300));
    }
    fn due(&self, now: std::time::Instant) -> bool {
        now >= self.repair || self.topology.is_some_and(|t| now >= t)
    }
    fn wait(&self, now: std::time::Instant) -> Duration {
        self.topology
            .map_or(self.repair, |t| t.min(self.repair))
            .saturating_duration_since(now)
    }
    fn scanned(&mut self, now: std::time::Instant) {
        self.repair = now + Duration::from_secs(300);
        self.topology = None;
    }
}
pub fn spawn(
    rx: Receiver<Command>,
    latest: Latest,
    generation: Arc<AtomicU64>,
    host: (usize, u32),
    controls: Controls,
    commands: SyncSender<Command>,
) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
        struct Com(bool);
        impl Drop for Com {
            fn drop(&mut self) {
                if self.0 {
                    // SAFETY: runs only when CoInitializeEx succeeded on this monitor thread.
                    unsafe {
                        CoUninitialize();
                    }
                }
            }
        }
        // SAFETY: initializes the monitor thread's apartment; Com uninitializes once on drop.
        let _com = Com(unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok());
        let dirty = Arc::new(AtomicBool::new(false));
        let changed = dirty.clone();
        let watchers = crate::discovery::start(Arc::new(move || {
            changed.store(true, Ordering::Release);
            let _ = commands.try_send(Command::DiscoveryChanged);
        }))
        .map_err(|error| {
            crate::diagnostics::warn(
                "device_watcher_unavailable",
                serde_json::json!({"error":error}),
            );
        })
        .ok();
        let gate = Arc::new(Gate::default());
        let publisher = Publisher {
            latest,
            generation,
            host: host.0,
            message: host.1,
        };
        let mut workers: Vec<Worker> = Vec::new();
        let mut previous_hid = None;
        let mut clock = ScanClock::new(std::time::Instant::now());
        loop {
            let first = match rx.recv_timeout(clock.wait(std::time::Instant::now())) {
                Ok(command) => Some(command),
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
                Err(mpsc::RecvTimeoutError::Timeout) => None,
            };
            let batch = Batch::collect(first, &rx);
            let now = std::time::Instant::now();
            if batch.discovery || dirty.swap(false, Ordering::AcqRel) {
                clock.event(now);
            }
            let periodic = now >= clock.repair;
            let needs_discovery = batch.needs_discovery() || clock.due(now);
            let topology_pending = batch.topology.is_some() || clock.topology.is_some();
            if batch.stop {
                break;
            }
            let Batch {
                refresh,
                invalidate,
                configure,
                topology,
                requested,
                ..
            } = batch;
            let interfaces = topology.as_deref().unwrap_or_default();
            let expected = publisher.generation.load(Ordering::Acquire);
            if expected == u64::MAX {
                break;
            }
            if !needs_discovery {
                for worker in workers.iter().filter(|w| requested.contains(&w.id)) {
                    worker.refresh();
                }
                continue;
            }
            if invalidate {
                for worker in &workers {
                    worker.cancel();
                }
                workers.clear();
            }
            let metadata = watchers
                .as_ref()
                .map(|w| w.take_metadata())
                .unwrap_or_default();
            let metadata_batteries = metadata.batteries;
            let metadata_changes = metadata.containers.map(|ids| {
                ids.iter()
                    .filter_map(|id| system::container_event_key(id))
                    .collect::<Vec<_>>()
            });
            let policy = controls.policy();
            let targets = discover_with(&policy, if periodic { None } else { watchers.as_ref() })
                .or_else(|error| {
                    crate::diagnostics::warn(
                        "device_discovery_retry",
                        serde_json::json!({"error":error}),
                    );
                    discover_with(&policy, None)
                });
            match targets {
                Ok(Discovery {
                    targets,
                    catalog,
                    hid_topology,
                }) => {
                    let changed_kinds = if topology_pending {
                        let previous: Vec<_> = workers.iter().map(|w| &w.target).collect();
                        changed_connection_kinds(
                            &previous,
                            &targets,
                            interfaces,
                            previous_hid.as_ref(),
                            hid_topology.as_ref(),
                        )
                    } else {
                        Vec::new()
                    };
                    if hid_topology.is_some() {
                        previous_hid = hid_topology;
                    }
                    if !changed_kinds.is_empty() {
                        crate::diagnostics::debug(
                            "device_topology_changed",
                            serde_json::json!({"device_kinds":changed_kinds,"interface_count":interfaces.len()}),
                        );
                    }
                    // A reconnect can keep its stable id but replace PnP nodes or HID paths.
                    // Recreate that worker instead of retaining an obsolete device handle.
                    reconcile_workers(
                        &mut workers,
                        &targets,
                        interfaces,
                        configure && !topology_pending,
                        &controls,
                    );
                    publisher.change(expected, |state| {
                        state.reconcile(&targets, &policy);
                        state.catalog = catalog;
                    });
                    for target in targets {
                        let connection_changed = connection_changed_for(&target, &changed_kinds);
                        let metadata = windows_peripheral(&target)
                            .and_then(|p| p.container.as_ref())
                            .and_then(|c| metadata_batteries.iter().find(|(id, _)| id == c))
                            .map(|(_, m)| m.clone());
                        if let Some(worker) = workers.iter().find(|w| w.id == target.id()) {
                            if metadata_wake(&target, &metadata_changes)
                                && let Ok(mut current) = worker.metadata.lock()
                            {
                                *current = metadata.clone();
                            }
                            if connection_changed {
                                worker.refresh_connection();
                            } else if refresh || requested.contains(&worker.id) {
                                worker.refresh();
                            } else if metadata_wake(&target, &metadata_changes) {
                                let _ = worker.tx.try_send(());
                            }
                        } else {
                            workers.push(Worker::new(
                                target,
                                publisher.clone(),
                                controls.clone(),
                                gate.clone(),
                                metadata,
                                connection_changed,
                            ));
                        }
                    }
                }
                Err(error) => {
                    crate::diagnostics::error(
                        "device_discovery_failed",
                        serde_json::json!({"error":error}),
                    );
                    publisher.change(expected, |state| state.error = Some(error));
                }
            }
            clock.scanned(std::time::Instant::now());
        }
        for worker in &workers {
            worker.cancel();
        }
        workers.clear();
    })
}

pub fn probe_all() -> Result<Vec<Sample>, String> {
    let latest = Arc::new(Mutex::new(None));
    let generation = Arc::new(AtomicU64::new(1));
    let (tx, rx) = mpsc::sync_channel(4);
    let worker = spawn(
        rx,
        latest.clone(),
        generation.clone(),
        (0, 0),
        Controls::new(settings::ProviderPreferences::default()),
        tx.clone(),
    );
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    let result = loop {
        let snapshot = latest.lock().ok().and_then(|s| s.clone());
        if let Some(snapshot) = snapshot {
            if let Some(error) = snapshot.error {
                break Err(error);
            }
            if snapshot
                .devices
                .iter()
                .all(|d| !d.result.as_ref().is_err_and(ReadError::is_pending))
                || std::time::Instant::now() >= deadline
            {
                break Ok(snapshot.devices);
            }
        }
        if std::time::Instant::now() >= deadline {
            break Err("设备发现超时".into());
        }
        thread::sleep(Duration::from_millis(20));
    };
    generation.store(u64::MAX, Ordering::Release);
    let _ = tx.send(Command::Stop);
    let _ = worker.join();
    result
}
