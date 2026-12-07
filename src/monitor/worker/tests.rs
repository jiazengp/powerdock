//! Script only the hardware boundary; use the real actor, gate and publisher.
mod admission;
mod lifecycle;

use super::*;
use crate::monitor::topology_tests::{keyboard_receiver, target};
use std::{collections::BTreeMap, sync::atomic::AtomicUsize, time::Instant};

const WAIT: Duration = Duration::from_secs(5);

#[test]
fn changing_only_keyboard_fallback_preserves_the_route_session() {
    use crate::monitor::discovery::CompositeTarget;
    let keyboard = keyboard_receiver("keyboard-container");
    let primary = Target::Keyboard(Box::new(CompositeTarget {
        device: keyboard.clone(),
        windows: None,
        standard: None,
    }));
    let with_fallback = Target::Keyboard(Box::new(CompositeTarget {
        device: keyboard,
        windows: None,
        standard: Some(hid_standard::Device::test_associated(
            "keyboard-container",
            "battery-route",
        )),
    }));
    let fixture = Fixture::new(std::slice::from_ref(&primary));
    let mut workers = vec![fixture.spawn(primary, "keyboard")];
    let first = fixture.next();
    let (session, old_epoch) = (first.session, first.epoch);
    first.complete(80);
    fixture.expect_percent(&with_fallback.id(), 80);

    reconcile_workers(
        &mut workers,
        std::slice::from_ref(&with_fallback),
        &[],
        true,
        &fixture.controls,
    );
    assert_eq!(workers.len(), 1);
    assert!(workers[0].target == with_fallback);
    let next = fixture.next();
    assert_eq!(next.session, session);
    assert!(!fixture.controls.accepts(&next.id, session, old_epoch));
    assert!(fixture.controls.accepts(&next.id, session, next.epoch));
    next.complete(81);
    fixture.expect_percent(&with_fallback.id(), 81);

    reconcile_workers(&mut workers, &[], &[], false, &fixture.controls);
    assert!(workers.is_empty());
}

#[test]
fn connection_switch_retries_are_short_and_bounded() {
    let now = Instant::now();
    let mut attempt = Some(ConnectionRetry { next: 0, due: now });
    assert_eq!(
        next_connection_retry(&mut attempt, true, now, now),
        Some(Duration::from_millis(500))
    );
    assert_eq!(
        next_connection_retry(
            &mut attempt,
            true,
            now + Duration::from_millis(500),
            now + Duration::from_millis(500)
        ),
        Some(Duration::from_secs(1))
    );
    assert_eq!(
        next_connection_retry(
            &mut attempt,
            true,
            now + Duration::from_millis(1500),
            now + Duration::from_millis(1500)
        ),
        None
    );
    assert!(attempt.is_none());
    let mut attempt = Some(ConnectionRetry { next: 0, due: now });
    assert_eq!(next_connection_retry(&mut attempt, false, now, now), None);
    assert_eq!(next_connection_retry(&mut attempt, true, now, now), None);
}

#[test]
fn early_metadata_wakes_do_not_spend_connection_retries() {
    let now = Instant::now();
    let mut attempt = Some(ConnectionRetry { next: 0, due: now });
    let early = now + Duration::from_millis(100);
    let due = now + Duration::from_millis(500);
    assert_eq!(
        next_connection_retry(&mut attempt, true, now, now),
        Some(Duration::from_millis(500))
    );
    assert_eq!(
        next_connection_retry(&mut attempt, true, early, early),
        Some(Duration::from_millis(400))
    );
    assert_eq!(
        next_connection_retry(&mut attempt, true, due, due),
        Some(Duration::from_secs(1))
    );
}

#[test]
fn connection_switch_rechecks_a_receiver_that_initially_does_not_answer() {
    let receiver = target("receiver", "rf-path");
    let fixture = Fixture::new(std::slice::from_ref(&receiver));
    fixture.controls.set_interval(300);
    let (started, reads) = mpsc::channel();
    let worker = Worker::start(
        receiver,
        fixture.publisher.clone(),
        fixture.controls.clone(),
        fixture.gate.clone(),
        None,
        false,
        move || {
            let mut read = 0;
            Reader::scripted(move |_, _, _| {
                read += 1;
                started.send(read).unwrap();
                if read == 2 {
                    return Err(ReadError::new(
                        Failure::SleepSuspected,
                        mchose::keyboard::WAITING,
                    ));
                }
                Ok(battery::Reading::new(
                    battery::Value::reported(80),
                    Kind::Mouse,
                    battery::Power::Unknown,
                ))
            })
        },
    );
    assert_eq!(reads.recv_timeout(WAIT).unwrap(), 1);
    worker.refresh_connection();
    assert_eq!(reads.recv_timeout(Duration::from_secs(3)).unwrap(), 2);
    assert_eq!(reads.recv_timeout(Duration::from_secs(3)).unwrap(), 3);
}

struct Started {
    id: String,
    session: u64,
    epoch: u64,
    reply: SyncSender<(Result<u8, ReadError>, Option<bool>)>,
}
impl Started {
    fn complete(self, percent: u8) {
        self.reply.send((Ok(percent), None)).unwrap();
    }
    fn fail(self, code: Failure, connection: Option<bool>) {
        self.reply
            .send((Err(ReadError::new(code, "scripted read")), connection))
            .unwrap();
    }
}

#[derive(Default)]
struct Activity {
    active: AtomicUsize,
    peak: AtomicUsize,
    receivers: Mutex<BTreeMap<String, usize>>,
}
struct ActiveRead(Arc<Activity>, String);
impl Drop for ActiveRead {
    fn drop(&mut self) {
        self.0.active.fetch_sub(1, Ordering::AcqRel);
        *self.0.receivers.lock().unwrap().get_mut(&self.1).unwrap() -= 1;
    }
}

struct Fixture {
    publisher: Publisher,
    controls: Controls,
    gate: Arc<Gate>,
    activity: Arc<Activity>,
    events: mpsc::Sender<Started>,
    started: Receiver<Started>,
}
impl Fixture {
    fn new(targets: &[Target]) -> Self {
        let mut policy = settings::ProviderPreferences::default();
        policy
            .enabled_experimental
            .insert(settings::Profile::HidStandardExperimental);
        Self::with_policy(targets, policy)
    }
    fn with_policy(targets: &[Target], policy: settings::ProviderPreferences) -> Self {
        let (events, started) = mpsc::channel();
        let fixture = Self {
            publisher: Publisher {
                latest: Arc::new(Mutex::new(None)),
                generation: Arc::new(AtomicU64::new(1)),
                host: 0,
                message: 0,
            },
            controls: Controls::new(policy.clone()),
            gate: Arc::default(),
            activity: Arc::default(),
            events,
            started,
        };
        fixture
            .publisher
            .change(1, |snapshot| snapshot.reconcile(targets, &policy));
        fixture
    }
    fn spawn(&self, target: Target, receiver: &str) -> Worker {
        let events = self.events.clone();
        let activity = self.activity.clone();
        let receiver = receiver.to_owned();
        Worker::start(
            target,
            self.publisher.clone(),
            self.controls.clone(),
            self.gate.clone(),
            None,
            false,
            move || {
                Reader::scripted(move |sample, _, expected| {
                    let active = activity.active.fetch_add(1, Ordering::AcqRel) + 1;
                    activity.peak.fetch_max(active, Ordering::AcqRel);
                    let _reading = ActiveRead(activity.clone(), receiver.clone());
                    {
                        let mut receivers = activity.receivers.lock().unwrap();
                        let count = receivers.entry(receiver.clone()).or_default();
                        *count += 1;
                        assert_eq!(*count, 1, "concurrent reads on one receiver");
                    }
                    let (reply, result) = mpsc::sync_channel(1);
                    events
                        .send(Started {
                            id: sample.id.clone(),
                            session: sample.session,
                            epoch: expected,
                            reply,
                        })
                        .unwrap();
                    // Intentionally ignore cancellation here: a driver can complete late.
                    let (percent, connection) = result
                        .recv_timeout(WAIT)
                        .map_err(|_| "timeout: scripted read")?;
                    sample.connection = connection.or(sample.connection);
                    Ok(battery::Reading::new(
                        battery::Value::reported(percent?),
                        Kind::Mouse,
                        battery::Power::Battery,
                    ))
                })
            },
        )
    }

    fn next(&self) -> Started {
        self.started
            .recv_timeout(WAIT)
            .expect("worker did not enter its read")
    }
    fn sample(&self, id: &str) -> Sample {
        self.publisher
            .latest
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .devices
            .iter()
            .find(|s| s.id == id)
            .unwrap()
            .clone()
    }
    fn expect_percent(&self, id: &str, percent: u8) {
        until(|| {
            self.sample(id)
                .result
                .as_ref()
                .is_ok_and(|reading| reading.percent() == Some(percent))
        });
    }
    fn expect_idle(&self) {
        assert_eq!(self.activity.active.load(Ordering::Acquire), 0);
        assert!(
            self.controls
                .0
                .lock()
                .unwrap()
                .workers
                .iter()
                .all(|w| w.epoch.strong_count() == 0)
        );
        let epoch = AtomicU64::new(1);
        let stopped = AtomicBool::new(false);
        let permits: Vec<_> = (0..MAX_PARALLEL_QUERIES)
            .map(|i| {
                self.gate
                    .acquire(
                        &format!("check-{i}"),
                        &epoch,
                        1,
                        &stopped,
                        Instant::now() + WAIT,
                    )
                    .unwrap()
            })
            .collect();
        drop(permits);
    }
}
fn until(mut condition: impl FnMut() -> bool) {
    let deadline = Instant::now() + WAIT;
    while !condition() {
        assert!(
            Instant::now() < deadline,
            "worker did not reach expected state"
        );
        thread::sleep(Duration::from_millis(1));
    }
}
