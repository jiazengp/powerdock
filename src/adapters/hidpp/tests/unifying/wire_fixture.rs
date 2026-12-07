//! Synthetic replies for the real OpenLogi register and feature readers.
use super::*;
use hidpp::{async_trait, channel::RawHidChannel};
use std::{error::Error, sync::Mutex};

mod worker_fixture;

type TransportError = Box<dyn Error + Send + Sync>;

#[derive(Clone, Copy)]
struct Slot {
    serial: Option<[u8; 4]>,
    unit: [u8; 4],
    percent: u8,
    ping_error: Option<ErrorType>,
    transport: u8,
    models: [u16; 3],
}

impl Slot {
    fn paired(tag: u8, percent: u8) -> Self {
        Self {
            serial: Some([1, 2, 3, tag]),
            unit: [9, 8, 7, tag],
            percent,
            ping_error: None,
            transport: (DeviceTransport::BTLE | DeviceTransport::E_QUAD).bits(),
            models: [0xb019, 0x4069, 0],
        }
    }
}

struct State {
    slots: Vec<Slot>,
    battery_requests: [u64; SLOT_COUNT],
    replace_during_capabilities: Option<Slot>,
    replace_during_battery: Option<Slot>,
    omit_battery_reply: Option<u8>,
    omit_pairing_reply: Option<u8>,
    delayed_pairing_error: Option<u8>,
    held_battery: Option<(async_channel::Sender<Vec<u8>>, Vec<u8>)>,
    battery_notice: Option<std::sync::mpsc::SyncSender<()>>,
}

struct ReceiverFixture {
    outgoing: async_channel::Sender<Vec<u8>>,
    incoming: async_channel::Receiver<Vec<u8>>,
    state: Arc<Mutex<State>>,
}

impl ReceiverFixture {
    fn register_reply(&self, subregister: u8) -> Result<(), TransportError> {
        let index = usize::from(subregister & 0x0f);
        let mut state = self.state.lock().unwrap();
        if state
            .omit_pairing_reply
            .take_if(|omitted| *omitted == subregister)
            .is_some()
        {
            return Ok(());
        }
        let no_pairing = [
            0x10,
            0xff,
            0x8f,
            0x83,
            0xb5,
            ErrorType::UnknownDevice.into(),
            0,
        ];
        if state
            .delayed_pairing_error
            .take_if(|deliver_on| *deliver_on == subregister)
            .is_some()
        {
            self.outgoing.try_send(no_pairing.to_vec())?;
        }
        let Some(slot) = state.slots.get(index) else {
            self.outgoing.try_send(no_pairing.to_vec())?;
            return Ok(());
        };
        let mut reply = [0; 20];
        reply[..5].copy_from_slice(&[0x11, 0xff, 0x83, 0xb5, subregister]);
        if subregister < 0x30 {
            reply[5..9].copy_from_slice(&[0, 8, 0x40, 0x69]);
            reply[11] = 2;
        } else {
            reply[5..9].copy_from_slice(&slot.serial.unwrap_or_default());
        }
        if subregister == 0x31 {
            // Same subregister on a truncated report must be ignored as well.
            self.outgoing
                .try_send(vec![0x10, 0xff, 0x83, 0xb5, 0x31, 1, 2])?;
            let mut late = reply;
            late[4] = 0x30;
            late[5..9].copy_from_slice(&state.slots[0].serial.unwrap_or_default());
            self.outgoing.try_send(late.to_vec())?;
        }
        self.outgoing.try_send(reply.to_vec())?;
        Ok(())
    }

    fn feature_reply(&self, request: &[u8]) -> Result<(), TransportError> {
        assert!(matches!(request, [0x10 | 0x11, 1..=6, _, _, _, _, ..]));
        let index = usize::from(request[1] - 1);
        let mut state = self.state.lock().unwrap();
        if let Some(error) = state
            .slots
            .get(index)
            .map_or(Some(ErrorType::UnknownDevice), |slot| slot.ping_error)
        {
            assert_eq!((request[2], request[3] >> 4), (0, 1));
            self.outgoing
                .try_send(vec![0x10, request[1], 0x8f, 0, request[3], error.into(), 0])?;
            return Ok(());
        }
        let mut reply = [0; 20];
        reply[0] = 0x11;
        reply[1..4].copy_from_slice(&request[1..4]);
        match (request[2], request[3] >> 4) {
            (0, 1) => reply[4] = 2,
            (0, 0) => {
                let feature = u16::from_be_bytes([request[4], request[5]]);
                reply[4] = match feature {
                    0x0003 => 3,
                    0x0005 => 5,
                    0x1004 => 7,
                    _ => panic!("unexpected root feature request"),
                };
                reply[6] = u8::from(feature == 0x0003);
            }
            (3, 0) => {
                let slot = state.slots[index];
                reply[4] = 1;
                reply[5..9].copy_from_slice(&slot.unit);
                reply[10] = slot.transport;
                let (model_bytes, _) = reply[11..17].as_chunks_mut::<2>();
                for (bytes, model) in model_bytes.iter_mut().zip(slot.models) {
                    *bytes = model.to_be_bytes();
                }
            }
            (5, 2) => reply[4] = 3,
            (7, 0) => {
                reply[4..6].copy_from_slice(&[15, 3]);
                if index == 0
                    && let Some(replacement) = state.replace_during_capabilities.take()
                {
                    state.slots[0] = replacement;
                }
            }
            (7, 1) => {
                state.battery_requests[index] += 1;
                if state.omit_battery_reply == Some(request[1]) {
                    state.omit_battery_reply = None;
                    reply[4..7].copy_from_slice(&[state.slots[index].percent, 4, 0]);
                    state.held_battery = Some((self.outgoing.clone(), reply.to_vec()));
                    if let Some(notice) = &state.battery_notice {
                        let _ = notice.try_send(());
                    }
                    return Ok(());
                }
                if index == 0
                    && let Some(replacement) = state.replace_during_battery.take()
                {
                    state.slots[0] = replacement;
                }
                reply[4..7].copy_from_slice(&[state.slots[index].percent, 4, 0]);
                if index == 1 {
                    let mut late = reply;
                    late[1] = 1;
                    late[4] = state.slots[0].percent;
                    self.outgoing.try_send(late.to_vec())?;
                }
            }
            _ => panic!("unexpected non-GET request"),
        }
        self.outgoing.try_send(reply.to_vec())?;
        Ok(())
    }
}

#[async_trait]
impl RawHidChannel for ReceiverFixture {
    fn vendor_id(&self) -> u16 {
        0x046d
    }
    fn product_id(&self) -> u16 {
        0xc52b
    }
    fn supports_short_long_hidpp(&self) -> Option<(bool, bool)> {
        Some((true, true))
    }

    async fn write_report(&self, request: &[u8]) -> Result<usize, TransportError> {
        match request {
            [
                0x10,
                0xff,
                0x83,
                0xb5,
                subregister @ (0x20..=0x25 | 0x30..=0x35),
                0,
                0,
            ] => self.register_reply(*subregister)?,
            _ => self.feature_reply(request)?,
        }
        Ok(request.len())
    }
    async fn read_report(&self, buffer: &mut [u8]) -> Result<usize, TransportError> {
        match self.incoming.recv().await {
            Ok(reply) => {
                buffer[..reply.len()].copy_from_slice(&reply);
                Ok(reply.len())
            }
            Err(_) => std::future::pending().await,
        }
    }
    async fn get_report_descriptor(&self, _: &mut [u8]) -> Result<usize, TransportError> {
        panic!("fixture has declared short and long reports")
    }
}

fn fixture_state() -> Arc<Mutex<State>> {
    Arc::new(Mutex::new(State {
        slots: vec![Slot::paired(0x30, 31), Slot::paired(0x31, 72)],
        battery_requests: [0; SLOT_COUNT],
        replace_during_capabilities: None,
        replace_during_battery: None,
        omit_battery_reply: None,
        omit_pairing_reply: None,
        delayed_pairing_error: None,
        held_battery: None,
        battery_notice: None,
    }))
}

fn connect(state: Arc<Mutex<State>>) -> Arc<HidppChannel> {
    let (outgoing, incoming) = async_channel::bounded(8);
    let fixture = ReceiverFixture {
        outgoing,
        incoming,
        state,
    };
    let channel = futures::executor::block_on(HidppChannel::from_raw_channel(fixture)).unwrap();
    Arc::new(channel)
}

fn channel() -> (Arc<HidppChannel>, Arc<Mutex<State>>) {
    let state = fixture_state();
    (connect(state.clone()), state)
}

fn session(container: &str) -> Arc<SharedReceiver> {
    use super::super::interface;
    let inventory = enumerate_from(&[
        interface(container, 0xc52b, 1),
        interface(container, 0xc52b, 2),
    ]);
    SharedReceiver::open_unifying(&inventory.receivers[0]).unwrap()
}

#[test]
fn documented_unifying_pairing_uses_slot_echo_and_distinguishes_same_model() {
    let (channel, _) = channel();
    let first = futures::executor::block_on(read_pairing(&channel, 1))
        .unwrap()
        .unwrap();
    let second = futures::executor::block_on(read_pairing(&channel, 2))
        .unwrap()
        .unwrap();
    assert_eq!(first.wpid, 0x4069);
    assert_eq!(second.wpid, first.wpid);
    assert_eq!(first.serial, Some([1, 2, 3, 0x30]));
    assert_eq!(second.serial, Some([1, 2, 3, 0x31]));
    for slot in [0, 7, 255] {
        assert!(futures::executor::block_on(read_pairing(&channel, slot)).is_err());
    }
}

#[test]
fn unifying_two_slots_route_battery_replies_and_observe_same_model_replacement() {
    use crate::monitor::Controls;

    let state = fixture_state();
    let shared = session("roster-replacement");
    let generation = AtomicU64::new(1);
    let capture = || {
        let roster = scan_slots(
            &generation,
            1,
            Instant::now() + ROSTER_BUDGET,
            SLOT_BUDGET,
            |slot, deadline| {
                shared.with_channel_using(
                    &generation,
                    1,
                    deadline,
                    |_, _| Ok(connect(state.clone())),
                    |_, channel| drive(probe_slot(&channel, slot), &generation, 1, deadline),
                )
            },
        )
        .unwrap();
        assert!(
            roster[2..]
                .iter()
                .all(|outcome| matches!(outcome, SlotScan::Observed(SlotProbe::Empty)))
        );
        snapshot_from("test-receiver", roster)
    };
    let before = capture().unwrap();
    let percentages =
        |snapshot: &Snapshot| snapshot.slots.each_ref().map(|slot| slot.reading.percent());
    assert_eq!(percentages(&before), [Some(31), Some(72)]);
    assert_ne!(
        before.slots[0].unit.evidence(),
        before.slots[1].unit.evidence()
    );
    let controls = Controls::new(settings::ProviderPreferences::default());
    let queued = before.slots[0].sample(&before.receiver, 1);
    let unchanged = before.slots[1].sample(&before.receiver, 2);
    let old_lease = controls.register_sample(&queued);
    let _sibling_lease = controls.register_sample(&unchanged);
    let accepts =
        |sample: &Sample| controls.accepts(&sample.id, sample.session, sample.reader_epoch);
    assert!(accepts(&queued));

    state.lock().unwrap().slots[0] = Slot::paired(0x32, 55);
    let after = capture().unwrap();
    assert_eq!(percentages(&after), [Some(55), Some(72)]);
    assert!(verify_same_model_replacement(&before, &after).is_ok());
    verify_replacement_preferences(&before, &after).unwrap();

    drop(old_lease);
    let replacement = after.slots[0].sample(&after.receiver, 3);
    let _replacement_lease = controls.register_sample(&replacement);
    assert!(!accepts(&queued));
    assert!(accepts(&replacement));
    assert!(accepts(&unchanged));
    assert_ne!(queued.id, replacement.id);
}

#[test]
fn unifying_roster_retires_a_timed_out_channel_and_continues_with_the_sibling() {
    let state = fixture_state();
    state.lock().unwrap().omit_battery_reply = Some(1);
    let shared = session("roster-timeout");
    let generation = AtomicU64::new(1);
    let mut leases = Vec::new();
    let roster = scan_slots(
        &generation,
        1,
        Instant::now() + ROSTER_BUDGET,
        Duration::from_millis(400),
        |slot, deadline| {
            shared.with_channel_using(
                &generation,
                1,
                deadline,
                |lifetime, lease| {
                    leases.push((lifetime, lease));
                    Ok(connect(state.clone()))
                },
                |_, channel| drive(probe_slot(&channel, slot), &generation, 1, deadline),
            )
        },
    )
    .unwrap();
    assert!(
        matches!(&roster[0], SlotScan::Indeterminate(reason) if reason.starts_with("timeout:"))
    );
    assert!(
        matches!(&roster[1], SlotScan::Observed(SlotProbe::Verified(sibling)) if sibling.reading.percent() == Some(72))
    );
    assert!(
        roster[2..]
            .iter()
            .all(|outcome| matches!(outcome, SlotScan::Observed(SlotProbe::Empty)))
    );
    let [(old_generation, old_lease), (new_generation, new_lease)] = leases.as_slice() else {
        panic!("Expected one reopen after slot 1 timed out");
    };
    assert!(Arc::ptr_eq(old_generation, new_generation));
    assert_eq!(*new_lease, old_lease + 1);
    assert_ne!(old_generation.load(Ordering::Acquire), *old_lease);
}

#[test]
fn delayed_pairing_error_after_channel_reopen_cannot_report_a_paired_sibling_empty() {
    let state = fixture_state();
    {
        let mut state = state.lock().unwrap();
        state.omit_pairing_reply = Some(0x20);
        // The old untagged response arrives before slot 2's actual reply.
        state.delayed_pairing_error = Some(0x21);
    }
    let shared = session("roster-delayed-pairing");
    let generation = AtomicU64::new(1);
    let roster = scan_slots(
        &generation,
        1,
        Instant::now() + ROSTER_BUDGET,
        SLOT_BUDGET,
        |slot, deadline| {
            shared.with_channel_using(
                &generation,
                1,
                deadline,
                |_, _| Ok(connect(state.clone())),
                |_, channel| drive(probe_slot(&channel, slot), &generation, 1, deadline),
            )
        },
    )
    .unwrap();
    assert!(matches!(&roster[0], SlotScan::Indeterminate(_)));
    assert!(
        matches!(&roster[1], SlotScan::Indeterminate(reason) if reason.contains("no slot-addressed confirmation"))
    );
    assert!(
        roster[2..]
            .iter()
            .all(|outcome| matches!(outcome, SlotScan::Observed(SlotProbe::Empty)))
    );
}

#[test]
fn unifying_roster_rejects_duplicate_units_without_marking_the_slots_empty() {
    let (channel, state) = channel();
    let mut state = state.lock().unwrap();
    state.slots[1].unit = state.slots[0].unit;
    drop(state);
    let generation = AtomicU64::new(1);
    let roster = scan_slots(
        &generation,
        1,
        Instant::now() + ROSTER_BUDGET,
        SLOT_BUDGET,
        |slot, deadline| drive(probe_slot(&channel, slot), &generation, 1, deadline),
    )
    .unwrap();
    assert!(roster[..2].iter().all(
        |outcome| matches!(outcome, SlotScan::Indeterminate(reason) if reason.contains("same Unit"))
    ));
    assert!(
        roster[2..]
            .iter()
            .all(|outcome| matches!(outcome, SlotScan::Observed(SlotProbe::Empty)))
    );
}

#[test]
fn unifying_channel_waits_for_its_own_receiver_without_blocking_another() {
    let first = session("serialized-receiver");
    let sibling = session("serialized-receiver");
    let independent = session("independent-receiver");
    let generation = AtomicU64::new(1);
    let (entered, entered_notice) = std::sync::mpsc::sync_channel(1);
    let (release, release_notice) = std::sync::mpsc::sync_channel(1);
    std::thread::scope(|scope| {
        let generation = &generation;
        let first_read = scope.spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(3);
            first.with_channel_using(
                generation,
                1,
                deadline,
                |_, _| Ok(connect(fixture_state())),
                |_, channel| {
                    entered.send(()).unwrap();
                    release_notice
                        .recv_timeout(Duration::from_secs(2))
                        .map_err(|error| error.to_string())?;
                    drive(read_slot(&channel, 1), generation, 1, deadline)
                },
            )
        });
        entered_notice.recv_timeout(Duration::from_secs(1)).unwrap();
        let deadline = Instant::now() + SLOT_BUDGET;
        let other = independent
            .with_channel_using(
                generation,
                1,
                deadline,
                |_, _| Ok(connect(fixture_state())),
                |_, channel| drive(read_slot(&channel, 2), generation, 1, deadline),
            )
            .unwrap();
        assert_eq!(other.reading.percent(), Some(72));

        let blocked: Result<(), String> = sibling.with_channel_using(
            generation,
            1,
            Instant::now() + Duration::from_millis(30),
            |_, _| panic!("A blocked slot must not open another channel for the receiver"),
            |_, _| panic!("Another slot still holds the receiver channel"),
        );
        assert!(matches!(blocked, Err(error) if error.starts_with("timeout:")));
        release.send(()).unwrap();
        assert_eq!(
            first_read.join().unwrap().unwrap().reading.percent(),
            Some(31)
        );
        let deadline = Instant::now() + SLOT_BUDGET;
        let second = sibling
            .with_channel_using(
                generation,
                1,
                deadline,
                |_, _| panic!("Successful slots on one receiver reuse the channel"),
                |_, channel| drive(read_slot(&channel, 2), generation, 1, deadline),
            )
            .unwrap();
        assert_eq!(second.reading.percent(), Some(72));
    });
}

#[test]
fn unifying_same_slot_number_on_two_receivers_does_not_share_an_endpoint() {
    let (first, _) = channel();
    let (second, second_state) = channel();
    // Even reused pairing serials and identical models are scoped to the receiver.
    second_state.lock().unwrap().slots[0].unit = [9, 8, 7, 0x42];
    let (first, second) = futures::executor::block_on(async {
        futures::join!(read_slot(&first, 1), read_slot(&second, 1))
    });
    let (first, second) = (first.unwrap(), second.unwrap());
    assert!(first.pairing == second.pairing);
    assert_eq!(first.unit.models, second.unit.models);
    assert_ne!(first.endpoint_id("one"), first.endpoint_id("two"));
    assert_ne!(first.unit.evidence(), second.unit.evidence());

    let mut directory = Some(Directory::default());
    let mut config = settings::Settings::default();
    let mut samples = [first.sample("one", 1), second.sample("two", 2)];
    let result = identity::reconcile(
        &mut directory,
        &mut config,
        &mut samples,
        |_| Ok(()),
        |_| Ok(()),
    );
    assert!(result.error.is_none());
    assert_ne!(samples[0].id, samples[1].id);
}

#[test]
fn unifying_rejects_replacement_during_capability_discovery_without_pairing_serial() {
    let (channel, state) = channel();
    {
        let mut state = state.lock().unwrap();
        state.slots[0].serial = None;
        state.replace_during_capabilities = Some(Slot {
            serial: None,
            ..Slot::paired(0x32, 55)
        });
    }
    let result = drive(
        read_slot(&channel, 1),
        &AtomicU64::new(1),
        1,
        Instant::now() + Duration::from_secs(2),
    );
    assert!(
        matches!(result, Err(error) if error == "Slot 1 Unit changed during capability discovery")
    );
}

#[test]
fn unifying_empty_and_paired_unreachable_slots_do_not_mask_the_sibling() {
    let (channel, state) = channel();
    let generation = AtomicU64::new(1);
    let probe = |index| {
        drive(
            probe_slot(&channel, index),
            &generation,
            1,
            Instant::now() + Duration::from_secs(2),
        )
        .unwrap()
    };
    let SlotProbe::Verified(first) = probe(1) else {
        panic!("expected live slot 1")
    };
    for (error, expected) in [
        (ErrorType::Busy, SlotUnavailable::Busy),
        (ErrorType::ResourceError, SlotUnavailable::Disconnected),
    ] {
        state.lock().unwrap().slots[0].ping_error = Some(error);
        assert!(
            matches!(probe(1), SlotProbe::Unavailable { pairing, reason }
                if pairing == first.pairing && reason == expected)
        );
        assert!(
            matches!(probe(2), SlotProbe::Verified(sibling) if sibling.reading.percent() == Some(72))
        );
    }
    assert!(matches!(probe(3), SlotProbe::Empty));
    assert!(matches!(probe(6), SlotProbe::Empty));
    state.lock().unwrap().slots[0].ping_error = None;
    assert!(
        matches!(probe(1), SlotProbe::Verified(awake) if awake.unit == first.unit && awake.endpoint_id("fixture") == first.endpoint_id("fixture"))
    );
}

#[test]
fn unifying_rejects_a_battery_reply_during_same_model_replacement_without_pairing_serial() {
    for new_unit in [[9, 8, 7, 0x32], [0; 4]] {
        let (channel, state) = channel();
        {
            let mut state = state.lock().unwrap();
            state.slots[0].serial = None;
            state.replace_during_battery = Some(Slot {
                serial: None,
                unit: new_unit,
                ..Slot::paired(0x32, 55)
            });
        }
        let result = drive(
            read_slot(&channel, 1),
            &AtomicU64::new(1),
            1,
            Instant::now() + Duration::from_secs(2),
        );
        assert!(
            matches!(result, Err(error) if error == "Slot 1 Unit changed during the battery read")
        );
    }
}

#[test]
fn unifying_rejects_unit_information_without_a_matching_equad_model() {
    let (channel, state) = channel();
    let generation = AtomicU64::new(1);
    let read = || {
        drive(
            read_slot(&channel, 1),
            &generation,
            1,
            Instant::now() + Duration::from_secs(2),
        )
    };
    let valid = state.lock().unwrap().slots[0];
    for slot in [
        Slot {
            transport: 0,
            ..valid
        },
        Slot {
            models: [0x4069, 0x407b, 0],
            ..valid
        },
    ] {
        state.lock().unwrap().slots[0] = slot;
        assert!(
            matches!(read(), Err(error) if error == "Slot 1 live eQuad PID disagrees with its pairing WPID")
        );
    }
    state.lock().unwrap().slots[0] = valid;
    assert!(read().is_ok());
}

#[test]
fn unifying_requires_unit_to_associate_a_battery_reply_with_a_slot() {
    let (channel, state) = channel();
    state.lock().unwrap().slots[0].unit = [0; 4];
    let result = drive(
        read_slot(&channel, 1),
        &AtomicU64::new(1),
        1,
        Instant::now() + Duration::from_secs(2),
    );
    assert!(matches!(result, Err(error) if error == "Slot 1 did not return a valid Unit ID"));
}
