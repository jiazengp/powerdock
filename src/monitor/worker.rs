//! One target actor: sessions, observations and bounded retry scheduling.
use super::reader::Reader;
use super::*;

#[cfg(test)]
mod tests;

const CONNECTION_RETRIES: [Duration; 2] = [Duration::from_millis(500), Duration::from_secs(1)];

struct ConnectionRetry {
    next: usize,
    due: std::time::Instant,
}

fn next_connection_retry(
    attempt: &mut Option<ConnectionRetry>,
    needs_retry: bool,
    query_started: std::time::Instant,
    query_finished: std::time::Instant,
) -> Option<Duration> {
    if needs_retry && let Some(retry) = attempt {
        // A metadata wake can read early without using up the scheduled attempt.
        if query_started < retry.due {
            return Some(retry.due.saturating_duration_since(query_finished));
        }
        if let Some(&delay) = CONNECTION_RETRIES.get(retry.next) {
            retry.next += 1;
            retry.due = query_finished + delay;
            return Some(delay);
        }
    }
    *attempt = None;
    None
}

pub(super) fn transfer_link_observation(sample: &mut Sample, link: &system::Link) {
    if sample.result.is_ok()
        && matches!(
            sample.source,
            Source::BluetoothGatt | Source::Windows | Source::Sennheiser
        )
    {
        sample.components = link.components.clone();
        sample.value_observation = link.observation;
    }
}

pub(super) struct Worker {
    pub(super) metadata: Arc<Mutex<Option<system::MetadataBattery>>>,
    pub(super) id: String,
    pub(super) target: Target,
    pub(super) tx: SyncSender<()>,
    force_uncached: Arc<AtomicBool>,
    connection_changed: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    epoch: Arc<AtomicU64>,
    session: u64,
    thread: Option<thread::JoinHandle<()>>,
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.cancel();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
impl Worker {
    pub(super) fn refresh(&self) {
        // Keep refresh intent even when a wake is already queued.
        self.force_uncached.store(true, Ordering::Release);
        let _ = self.tx.try_send(());
    }
    pub(super) fn refresh_connection(&self) {
        self.connection_changed.store(true, Ordering::Release);
        self.refresh();
    }
    pub(super) fn cancel(&self) {
        self.stop.store(true, Ordering::Release);
        self.epoch.fetch_add(1, Ordering::AcqRel);
        let _ = self.tx.try_send(());
    }
    pub(super) fn update_target(&mut self, target: &Target, controls: &Controls) -> bool {
        let mut state = controls.0.lock().unwrap_or_else(|e| e.into_inner());
        let Some(registration) = state.workers.iter_mut().find(|r| r.session == self.session)
        else {
            return false;
        };
        self.target = target.clone();
        registration.target = Arc::new(target.clone());
        self.epoch.fetch_add(1, Ordering::AcqRel);
        drop(state);
        self.refresh();
        true
    }
    pub(super) fn new(
        target: Target,
        publisher: Publisher,
        controls: Controls,
        gate: Arc<Gate>,
        initial_metadata: Option<system::MetadataBattery>,
        connection_changed: bool,
    ) -> Self {
        Self::start(
            target,
            publisher,
            controls,
            gate,
            initial_metadata,
            connection_changed,
            Reader::new,
        )
    }
    fn start(
        target: Target,
        publisher: Publisher,
        controls: Controls,
        gate: Arc<Gate>,
        initial_metadata: Option<system::MetadataBattery>,
        connection_changed: bool,
        initialize: impl FnOnce() -> Reader + Send + 'static,
    ) -> Self {
        let metadata = Arc::new(Mutex::new(initial_metadata));
        let query_metadata = metadata.clone();
        let id = target.id();
        let (tx, rx) = mpsc::sync_channel(2);
        let force_uncached = Arc::new(AtomicBool::new(false));
        let requested_uncached = force_uncached.clone();
        let connection_changed = Arc::new(AtomicBool::new(connection_changed));
        let requested_connection_check = connection_changed.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        let identity = target.clone();
        let epoch = Arc::new(AtomicU64::new(1));
        static SESSIONS: AtomicU64 = AtomicU64::new(1);
        let session_id = SESSIONS.fetch_add(1, Ordering::Relaxed);
        {
            let mut state = controls.0.lock().unwrap_or_else(|e| e.into_inner());
            state.workers.retain(|w| w.epoch.strong_count() > 0);
            state.workers.push(Registration {
                id: id.clone(),
                session: session_id,
                epoch: Arc::downgrade(&epoch),
                target: Arc::new(target.clone()),
                wake: tx.clone(),
            });
        }
        let query_epoch = epoch.clone();
        let wake_tx = tx.clone();
        let wake: gatt::Wake = Arc::new(move || {
            let _ = wake_tx.try_send(());
        });
        let gate_key = match &target {
            Target::Local(t) => t
                .device
                .metadata
                .container
                .as_deref()
                .map(str::to_ascii_lowercase)
                .unwrap_or_else(|| target.id()),
            Target::SteelSeries(t) => t.device.container.clone().unwrap_or_else(|| target.id()),
            Target::VendorStatus(endpoint) => vendor_status::receiver_container(&endpoint.metadata)
                .map(str::to_ascii_lowercase)
                .unwrap_or_else(|| target.id()),
            Target::Mchose(d) => d.container.clone().unwrap_or_else(|| target.id()),
            Target::Keyboard(t) => t.device.container.clone().unwrap_or_else(|| target.id()),
            Target::Hidpp(t) => t
                .device
                .container
                .clone()
                .unwrap_or_else(|| t.device.gate_key()),
            Target::Hid(d) => d.container.clone().unwrap_or_else(|| target.id()),
            Target::Windows(d) => d.container.clone().unwrap_or_else(|| target.id()),
        }
        .to_ascii_lowercase();
        let thread = thread::spawn(move || {
            let mut reader = initialize();
            let mut timeout = Duration::ZERO;
            let mut failures = 0u64;
            let mut last_epoch = 1;
            let mut connection_epoch = 0;
            let mut connection_retry = None;
            while !matches!(
                rx.recv_timeout(timeout),
                Err(mpsc::RecvTimeoutError::Disconnected)
            ) {
                while rx.try_recv().is_ok() {}
                if stopped.load(Ordering::Acquire) {
                    break;
                }
                let expected = publisher.generation.load(Ordering::Acquire);
                if expected == u64::MAX {
                    break;
                }
                let (target, policy, query_expected) = {
                    let state = controls.0.lock().unwrap_or_else(|e| e.into_inner());
                    let Some(registration) = state.workers.iter().find(|r| r.session == session_id)
                    else {
                        break;
                    };
                    (
                        registration.target.clone(),
                        state.policy.clone(),
                        query_epoch.load(Ordering::Acquire),
                    )
                };
                let mut sample = target.sample_for(&policy);
                sample.session = session_id;
                sample.reader_epoch = query_expected;
                if last_epoch != query_expected {
                    reader.reset();
                    failures = 0;
                    last_epoch = query_expected;
                    connection_retry = None;
                }
                if requested_connection_check.swap(false, Ordering::AcqRel) {
                    connection_retry = Some(ConnectionRetry {
                        next: 0,
                        due: std::time::Instant::now(),
                    });
                }
                reader.link.wake = Some(wake.clone());
                reader.link.metadata = query_metadata.lock().ok().and_then(|m| m.clone());
                reader.link.force_uncached =
                    requested_uncached.swap(false, Ordering::AcqRel) || connection_retry.is_some();
                let query_started = std::time::Instant::now();
                let permit = if reader.has_vendor_subscription(&target) {
                    Ok(None)
                } else {
                    gate.acquire(
                        &gate_key,
                        &query_epoch,
                        query_expected,
                        &stopped,
                        query_started + Duration::from_secs(2),
                    )
                    .map(Some)
                };
                sample.result = if let Err(error) = &permit {
                    Err(error.clone())
                } else {
                    reader.read(&target, &mut sample, &query_epoch, query_expected, &policy)
                };
                drop(permit);
                sample.at = settings::now();
                sample.clock = std::time::Instant::now();
                transfer_link_observation(&mut sample, &reader.link);
                let failure = sample.result.as_ref().err().map(ReadError::code);
                let waiting_for_connection =
                    matches!(
                        failure,
                        Some(
                            Failure::Busy
                                | Failure::SleepSuspected
                                | Failure::Timeout
                                | Failure::Disconnected
                                | Failure::BudgetDeferred
                                | Failure::ReadFailed
                        )
                    ) || sample.result.as_ref().is_ok_and(|r| !r.connected);
                let query_finished = std::time::Instant::now();
                let connection_delay = next_connection_retry(
                    &mut connection_retry,
                    waiting_for_connection,
                    query_started,
                    query_finished,
                );
                let elapsed = query_finished.duration_since(query_started);
                let previous_failures = failures;
                let invalid_vendor_report = reader.has_vendor_subscription(&target)
                    && failure == Some(Failure::InvalidReply);
                if failure.is_some_and(|e| !e.soft()) && !invalid_vendor_report {
                    failures = (failures + 1).min(5);
                    reader.clear_sessions();
                } else {
                    failures = 0;
                }
                // Serialize publication against configuration changes. An old source
                // cannot publish between cancellation and removal of its qualification.
                let control_state = controls.0.lock().unwrap_or_else(|e| e.into_inner());
                let accepted = query_epoch.load(Ordering::Acquire) == query_expected
                    && !stopped.load(Ordering::Acquire);
                let scheduled_wait = accepted.then(|| {
                    if invalid_vendor_report {
                        return reader
                            .vendor_invalid_until()
                            .map_or(Duration::ZERO, |deadline| {
                                deadline.saturating_duration_since(query_finished)
                            });
                    }
                    let wait = connection_delay.unwrap_or_else(|| {
                        Duration::from_secs(next_poll(
                            failure,
                            controls.interval(),
                            failures,
                            reader.link.subscribed,
                        ))
                    });
                    if sample.result.is_ok()
                        && let Some(valid_for) = reader.status_valid_for(sample.source)
                        && let Some((_, observed)) = sample.value_observation
                    {
                        return wait
                            .min((observed + valid_for).saturating_duration_since(query_finished));
                    }
                    wait
                });
                crate::diagnostics::device_query(
                    &sample,
                    elapsed,
                    previous_failures,
                    scheduled_wait.filter(|_| failure.is_some() || waiting_for_connection),
                );
                let Some(wait) = scheduled_wait else {
                    continue;
                };
                if sample.connection_status() == Some(false) {
                    connection_epoch += 1;
                }
                sample.connection_epoch = connection_epoch;
                publisher.change(expected, |state| state.update_sample(sample));
                drop(control_state);
                timeout = wait;
            }
        });
        Self {
            metadata,
            id,
            target: identity,
            tx,
            force_uncached,
            connection_changed,
            stop,
            epoch,
            session: session_id,
            thread: Some(thread),
        }
    }
}
