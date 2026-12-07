//! Keep the production actor, reader and HID++ channel, replacing the raw receiver only.
use super::*;
use crate::{battery::Failure, monitor::slot_acceptance::SlotMonitor};

struct TestReceiver {
    receiver: Receiver,
    shared: Arc<SharedReceiver>,
    state: Arc<Mutex<State>>,
}

impl TestReceiver {
    fn new(container: &str) -> Self {
        use super::super::super::interface;

        let mut inventory = enumerate_from(&[
            interface(container, 0xc52b, 1),
            interface(container, 0xc52b, 2),
        ]);
        let receiver = inventory.receivers.remove(0);
        let shared = SharedReceiver::open_unifying(&receiver).unwrap();
        Self {
            receiver,
            shared,
            state: fixture_state(),
        }
    }

    fn devices(&self) -> Vec<Device> {
        let generation = AtomicU64::new(1);
        let roster = scan_slots(
            &generation,
            1,
            Instant::now() + ROSTER_BUDGET,
            SLOT_BUDGET,
            |slot, deadline| {
                self.shared.with_channel_using(
                    &generation,
                    1,
                    deadline,
                    |_, _| Ok(connect(self.state.clone())),
                    |_, channel| drive(probe_slot(&channel, slot), &generation, 1, deadline),
                )
            },
        )
        .unwrap();
        roster
            .into_iter()
            .filter_map(|outcome| match outcome {
                SlotScan::Observed(SlotProbe::Verified(evidence)) => {
                    Some(evidence.device_for(&self.receiver).unwrap())
                }
                SlotScan::Observed(SlotProbe::Empty) => None,
                _ => panic!("The fixture must prove each paired slot before monitoring"),
            })
            .collect()
    }
}

fn wait_percent(monitor: &SlotMonitor, device: &Device, percent: u8) -> Sample {
    let sample = monitor
        .wait_sample(&device.id, |sample| {
            sample
                .result
                .as_ref()
                .is_ok_and(|reading| reading.percent() == Some(percent))
        })
        .unwrap();
    assert_eq!(sample.identity, device.slot.unwrap().unit.evidence());
    assert!(monitor.accepts(&sample));
    sample
}

#[test]
fn verified_slot_workers_keep_units_and_preferences_separate_after_same_model_replacement() {
    let fixture = TestReceiver::new("worker-same-model-replacement");
    let devices = fixture.devices();
    let mut monitor = SlotMonitor::new();
    let catalog = monitor.replace_slots(devices.clone()).unwrap();
    assert_eq!(catalog.len(), 2);
    assert!(
        catalog
            .iter()
            .all(|candidate| candidate.scheduling == "active")
    );
    let old = wait_percent(&monitor, &devices[0], 31);
    let sibling = wait_percent(&monitor, &devices[1], 72);

    let mut directory = Some(Directory::default());
    let mut config = settings::Settings::default();
    let mut before = [old.clone(), sibling.clone()];
    let result = identity::reconcile(
        &mut directory,
        &mut config,
        &mut before,
        |_| Ok(()),
        |_| Ok(()),
    );
    assert!(result.error.is_none());
    let old_id = before[0].id.clone();
    config.configure_device_threshold(&old_id, Some(0)).unwrap();
    config.alert_memory(&old_id).sent(settings::now());
    config
        .device_kind_overrides
        .insert(old_id.clone(), battery::Kind::Keyboard);

    let reads_before_replacement = {
        let mut state = fixture.state.lock().unwrap();
        state.slots[0] = Slot::paired(0x32, 55);
        state.battery_requests[0]
    };
    monitor.refresh(&devices[0].id).unwrap();
    monitor
        .wait_sample(&devices[0].id, |sample| {
            sample
                .result
                .as_ref()
                .is_err_and(|error| error.code() == Failure::Disconnected)
                && sample.connection_status() == Some(false)
        })
        .unwrap();
    assert_eq!(
        fixture.state.lock().unwrap().battery_requests[0],
        reads_before_replacement
    );

    let replacement_devices = fixture.devices();
    assert_ne!(replacement_devices[0].id, devices[0].id);
    assert_eq!(replacement_devices[1].id, devices[1].id);
    monitor.replace_slots(replacement_devices.clone()).unwrap();
    assert!(!monitor.accepts(&old));
    assert!(!monitor.contains(&old.id));
    assert!(monitor.accepts(&sibling));
    let replacement = wait_percent(&monitor, &replacement_devices[0], 55);
    let current_sibling = wait_percent(&monitor, &replacement_devices[1], 72);
    assert_eq!(current_sibling.session, sibling.session);

    let mut after = [replacement, current_sibling];
    let result = identity::reconcile(
        &mut directory,
        &mut config,
        &mut after,
        |_| Ok(()),
        |_| panic!("A replacement must not migrate the old Unit's settings"),
    );
    assert!(result.error.is_none());
    assert_ne!(after[0].id, old_id);
    assert_eq!(after[1].id, before[1].id);
    assert_eq!(config.threshold_for(&after[0].id), config.threshold);
    assert!(!config.device_alerts.contains_key(&after[0].id));
    assert!(!config.device_kind_overrides.contains_key(&after[0].id));
    assert_eq!(config.threshold_for(&old_id), 0);
    assert!(config.device_alerts[&old_id].latched);
    assert_eq!(
        config.device_kind_overrides[&old_id],
        battery::Kind::Keyboard
    );
}

#[test]
fn cancelling_a_slot_worker_discards_its_delayed_wire_reply_and_preserves_the_sibling() {
    let fixture = TestReceiver::new("worker-late-slot-reply");
    let devices = fixture.devices();
    let mut monitor = SlotMonitor::new();
    monitor.replace_slots(devices.clone()).unwrap();
    let old = wait_percent(&monitor, &devices[0], 31);
    let sibling = wait_percent(&monitor, &devices[1], 72);
    let (notice, read_started) = std::sync::mpsc::sync_channel(1);
    {
        let mut state = fixture.state.lock().unwrap();
        state.omit_battery_reply = Some(1);
        state.battery_notice = Some(notice);
    }
    monitor.refresh(&devices[0].id).unwrap();
    read_started.recv_timeout(Duration::from_secs(2)).unwrap();
    monitor.replace_slots(vec![devices[1].clone()]).unwrap();
    assert!(!monitor.accepts(&old));
    assert!(!monitor.contains(&old.id));
    assert!(monitor.accepts(&sibling));
    {
        let mut state = fixture.state.lock().unwrap();
        let (wire, late) = state.held_battery.take().unwrap();
        let _ = wire.try_send(late);
        state.slots[0] = Slot::paired(0x33, 49);
    }
    let replacement = fixture.devices();
    monitor.replace_slots(replacement.clone()).unwrap();
    wait_percent(&monitor, &replacement[0], 49);
    let still_sibling = wait_percent(&monitor, &replacement[1], 72);
    assert_eq!(still_sibling.session, sibling.session);
    assert!(!monitor.contains(&old.id));
}

#[test]
fn revoking_the_shared_reader_rejects_both_slot_workers_without_more_requests() {
    let fixture = TestReceiver::new("worker-revoke-slots");
    let devices = fixture.devices();
    let mut monitor = SlotMonitor::new();
    monitor.replace_slots(devices.clone()).unwrap();
    let before = [
        wait_percent(&monitor, &devices[0], 31),
        wait_percent(&monitor, &devices[1], 72),
    ];
    let requests = fixture.state.lock().unwrap().battery_requests;
    monitor.disable_reader();
    for (device, previous) in devices.iter().zip(&before) {
        assert!(!monitor.accepts(previous));
        monitor
            .wait_sample(&device.id, |sample| {
                sample
                    .result
                    .as_ref()
                    .is_err_and(|error| error.code() == Failure::Unsupported)
            })
            .unwrap();
    }
    assert_eq!(fixture.state.lock().unwrap().battery_requests, requests);
}

#[test]
fn verified_receiver_slots_share_the_monitor_budget_and_keep_deferred_slots_in_the_catalog() {
    let fixtures: Vec<_> = (0..3)
        .map(|index| {
            let fixture = TestReceiver::new(&format!("worker-receiver-budget-{index}"));
            fixture.state.lock().unwrap().slots = (0..SLOT_COUNT)
                .map(|slot| Slot::paired((index * SLOT_COUNT + slot + 1) as u8, 40))
                .collect();
            fixture
        })
        .collect();
    let devices: Vec<_> = fixtures.iter().flat_map(TestReceiver::devices).collect();
    let baseline: Vec<_> = fixtures
        .iter()
        .map(|fixture| fixture.state.lock().unwrap().battery_requests)
        .collect();
    let mut monitor = SlotMonitor::new();
    let catalog = monitor.replace_slots(devices.clone()).unwrap();
    assert_eq!(catalog.len(), 18);
    assert_eq!(
        catalog
            .iter()
            .filter(|candidate| candidate.scheduling == "active")
            .count(),
        battery::MAX_DEVICES
    );
    assert_eq!(
        catalog
            .iter()
            .filter(|candidate| candidate.scheduling == "budget_deferred")
            .count(),
        2
    );
    for candidate in catalog
        .iter()
        .filter(|candidate| candidate.scheduling == "active")
    {
        let device = devices
            .iter()
            .find(|device| device.id == candidate.id)
            .unwrap();
        wait_percent(&monitor, device, 40);
    }
    for (index, device) in devices.iter().enumerate() {
        let active = catalog
            .iter()
            .find(|candidate| candidate.id == device.id)
            .unwrap()
            .scheduling
            == "active";
        assert_eq!(monitor.contains(&device.id), active);
        let reads = fixtures[index / SLOT_COUNT]
            .state
            .lock()
            .unwrap()
            .battery_requests[index % SLOT_COUNT];
        assert_eq!(
            reads - baseline[index / SLOT_COUNT][index % SLOT_COUNT],
            u64::from(active)
        );
    }
}
