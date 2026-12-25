use super::super::{
    Device, Observation, Receiver, device, enumerate_from, features,
    session::{SharedReceiver, drive},
};
use crate::{
    battery::{self, Reading, Sample, Source},
    identity::{self, Directory},
    settings,
};
use hidpp::{
    channel::{HidppChannel, HidppMessage},
    device::{Device as ProtocolDevice, DeviceError},
    feature::{
        CreatableFeature,
        device_information::{DeviceInformationFeature, DeviceTransport},
    },
    protocol::v10::{ErrorType, Hidpp10Error, MessageType},
};
use std::{
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

mod wire_fixture;

const SLOT_COUNT: usize = 6;
const ROSTER_BUDGET: Duration = Duration::from_secs(6);
const SLOT_BUDGET: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, PartialEq, Eq)]
struct Pairing {
    wpid: u16,
    serial: Option<[u8; 4]>,
}

async fn read_pairing_register(
    channel: &HidppChannel,
    subregister: u8,
) -> Result<[u8; 16], Hidpp10Error> {
    let get = u8::from(MessageType::GetLongRegister);
    let error = u8::from(MessageType::Error);
    let reply = channel
        .send_with_timeout(
            HidppMessage::Short([0xff, get, 0xb5, subregister, 0, 0]),
            // The generic register helper also accepts a short success and pads
            // its payload. Pairing fields require the documented long response.
            move |reply| match reply {
                HidppMessage::Long(bytes) => bytes[..4] == [0xff, get, 0xb5, subregister],
                HidppMessage::Short(bytes) => bytes[..4] == [0xff, error, get, 0xb5],
            },
            Duration::from_millis(300),
        )
        .await?;
    match reply {
        HidppMessage::Long([_, _, _, data @ ..]) => Ok(data),
        HidppMessage::Short([_, _, _, _, code, _]) => Err(Hidpp10Error::RegisterAccess(
            ErrorType::try_from(code).map_err(|_| Hidpp10Error::UnsupportedResponse)?,
        )),
    }
}

// Logitech HID++ 1.0 specification for Unifying receivers, §§ 4.5.1–4.5.2.
// Slot 1 selects subregisters 0x20 and 0x30. Both replies echo the subregister.
async fn read_pairing(channel: &HidppChannel, slot: u8) -> Result<Option<Pairing>, String> {
    if !(1..=SLOT_COUNT as u8).contains(&slot) {
        return Err("unsupported: Unifying slot outside 1..=6".into());
    }
    let read = |base| read_pairing_register(channel, base + slot - 1);
    let basic = match read(0x20).await {
        Ok(basic) => basic,
        Err(Hidpp10Error::RegisterAccess(ErrorType::UnknownDevice)) => return Ok(None),
        Err(error) => return Err(format!("slot {slot}: basic pairing read failed: {error:?}")),
    };
    let wpid = u16::from_be_bytes([basic[3], basic[4]]);
    if matches!(wpid, 0 | 0xffff) {
        return Err(format!("slot {slot}: invalid wireless product ID"));
    }
    let extended = read(0x30)
        .await
        .map_err(|error| format!("slot {slot}: extended pairing read failed: {error:?}"))?;
    let serial = [extended[1], extended[2], extended[3], extended[4]];
    Ok(Some(Pairing {
        wpid,
        serial: (!matches!(serial, [0, 0, 0, 0] | [255, 255, 255, 255])).then_some(serial),
    }))
}

struct SlotEvidence {
    index: u8,
    pairing: Pairing,
    unit: features::UnitInfo,
    reading: Reading,
    received: (u64, Instant),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::adapters::hidpp) struct SlotBinding {
    index: u8,
    pairing: Pairing,
    unit: features::UnitInfo,
}

impl SlotBinding {
    fn endpoint_id(&self, receiver: &str) -> String {
        // The slot number is a routing address. A replacement must not reuse
        // the old endpoint alias, even if it has the same model.
        battery::key(
            "unifying-slot",
            &format!(
                "{receiver}:{}:{:04x}:{:02x?}:{:02x?}:{:04x?}",
                self.index, self.pairing.wpid, self.pairing.serial, self.unit.id, self.unit.models,
            ),
        )
    }

    pub(in crate::adapters::hidpp) async fn read(
        self,
        channel: &Arc<HidppChannel>,
    ) -> Result<Observation, String> {
        let evidence = match probe_slot_matching(channel, self.index, Some(self)).await? {
            SlotProbe::Verified(evidence) if evidence.binding() == self => evidence,
            SlotProbe::Unavailable {
                pairing,
                reason: SlotUnavailable::Busy,
            } if pairing == self.pairing => return Err("busy: Unifying slot is busy".into()),
            _ => {
                return Err(
                    "disconnected: Unifying slot pairing or Unit changed or is unavailable".into(),
                );
            }
        };
        Ok(Observation {
            reading: evidence.reading,
            identity: evidence.unit.evidence(),
        })
    }
}

impl SlotEvidence {
    fn binding(&self) -> SlotBinding {
        SlotBinding {
            index: self.index,
            pairing: self.pairing,
            unit: self.unit,
        }
    }

    fn endpoint_id(&self, receiver: &str) -> String {
        self.binding().endpoint_id(receiver)
    }

    fn device_for(&self, receiver: &Receiver) -> Result<Device, String> {
        if !receiver.unifying_inventory_candidate() {
            return Err("unsupported: Unifying slot requires a qualified C52B receiver".into());
        }
        Ok(Device {
            id: self.endpoint_id(&receiver.route.key),
            name: format!("Logitech {:04X}", self.pairing.wpid),
            container: None,
            kind: self.reading.kind,
            route: receiver.route.clone(),
            slot: Some(self.binding()),
        })
    }

    fn sample(&self, receiver: &str, session: u64) -> Sample {
        Sample {
            id: self.endpoint_id(receiver),
            name: format!("Logitech {:04X}", self.pairing.wpid),
            source: Source::LogitechHidpp,
            evidence_scope: crate::battery::EvidenceScope::Device,
            kind: self.reading.kind,
            connection: Some(self.reading.connected),
            at: self.received.0,
            clock: self.received.1,
            identity: self.unit.evidence(),
            identity_endpoint: None,
            session,
            reader_epoch: 1,
            connection_epoch: 0,
            value_observation: None,
            result: Ok(self.reading.clone()),
            components: vec![],
        }
    }
}

struct Snapshot {
    receiver: String,
    slots: [SlotEvidence; 2],
}

enum SlotProbe {
    Empty,
    Unavailable {
        pairing: Pairing,
        reason: SlotUnavailable,
    },
    Verified(SlotEvidence),
}

enum SlotScan {
    NotChecked,
    Observed(SlotProbe),
    Indeterminate(String),
}

fn scan_slots(
    generation: &AtomicU64,
    expected: u64,
    deadline: Instant,
    slot_budget: Duration,
    mut probe: impl FnMut(u8, Instant) -> Result<SlotProbe, String>,
) -> Result<[SlotScan; SLOT_COUNT], String> {
    let mut slots = std::array::from_fn(|_| SlotScan::NotChecked);
    for (index, outcome) in slots.iter_mut().enumerate() {
        if generation.load(Ordering::Acquire) != expected {
            return Err("cancelled: Unifying inventory generation changed".into());
        }
        let now = Instant::now();
        if now >= deadline {
            break;
        }
        let slot_deadline = deadline.min(now + slot_budget);
        *outcome = match probe(index as u8 + 1, slot_deadline) {
            Ok(probe) if Instant::now() < slot_deadline => SlotScan::Observed(probe),
            Ok(_) => SlotScan::Indeterminate("timeout: Unifying slot result was late".into()),
            Err(error) => SlotScan::Indeterminate(error),
        };
    }
    if generation.load(Ordering::Acquire) != expected {
        return Err("cancelled: Unifying inventory generation changed".into());
    }
    let duplicates = slots.each_ref().map(|outcome| {
        let SlotScan::Observed(SlotProbe::Verified(current)) = outcome else { return false };
        slots.iter().filter(|candidate| {
            matches!(candidate, SlotScan::Observed(SlotProbe::Verified(other)) if other.unit == current.unit)
        }).count() > 1
    });
    for (outcome, duplicated) in slots.iter_mut().zip(duplicates) {
        if duplicated {
            *outcome =
                SlotScan::Indeterminate("The same Unit identity answered in multiple slots".into());
        }
    }
    Ok(slots)
}

#[test]
fn unifying_inventory_cancels_an_obsolete_scan_and_leaves_unchecked_slots_distinct() {
    let generation = AtomicU64::new(1);
    let expired = scan_slots(&generation, 1, Instant::now(), SLOT_BUDGET, |_, _| {
        panic!("An expired inventory must not open or query a collection")
    })
    .unwrap();
    assert!(
        expired
            .iter()
            .all(|slot| matches!(slot, SlotScan::NotChecked))
    );
    let mut tried = Vec::new();
    let cancelled = scan_slots(
        &generation,
        1,
        Instant::now() + ROSTER_BUDGET,
        SLOT_BUDGET,
        |slot, _| {
            tried.push(slot);
            generation.fetch_add(1, Ordering::AcqRel);
            Ok(SlotProbe::Empty)
        },
    );
    assert!(matches!(cancelled, Err(error) if error.starts_with("cancelled:")));
    assert_eq!(tried, [1]);
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SlotUnavailable {
    Busy,
    Disconnected,
}

async fn slot_ping_error(channel: &HidppChannel, slot: u8) -> Result<Option<ErrorType>, String> {
    let ping = 0x10 | channel.get_sw_id().to_lo();
    let error = u8::from(MessageType::Error);
    let reply = channel
        .send_with_timeout(
            HidppMessage::Short([slot, 0, ping, 0, 0, 0]),
            move |reply| match reply {
                HidppMessage::Short(bytes) => {
                    bytes[..4] == [slot, error, 0, ping] || bytes[..3] == [slot, 0, ping]
                }
                HidppMessage::Long(bytes) => bytes[..3] == [slot, 0, ping],
            },
            Duration::from_millis(300),
        )
        .await
        .map_err(features::channel_error)?;
    match reply {
        HidppMessage::Short([_, header, _, _, code, _]) if header == error => {
            ErrorType::try_from(code)
                .map(Some)
                .map_err(|_| format!("Slot {slot} returned an unknown ping error"))
        }
        _ => Ok(None),
    }
}

fn verify_same_model_replacement(before: &Snapshot, after: &Snapshot) -> Result<(), String> {
    if before.receiver != after.receiver {
        return Err("Replacement must use the same receiver".into());
    }
    let [old, unchanged] = &before.slots;
    let [replacement, control] = &after.slots;
    if old.pairing.wpid != replacement.pairing.wpid || old.unit.models != replacement.unit.models {
        return Err("Use a replacement with the same WPID and HID++ model in slot 1".into());
    }
    let (Some(old_serial), Some(new_serial)) = (old.pairing.serial, replacement.pairing.serial)
    else {
        return Err("Both slot 1 pairings must provide a serial".into());
    };
    if old_serial == new_serial || old.unit.id == replacement.unit.id {
        return Err("Slot 1 did not provide separate pairing serial and Unit evidence".into());
    }
    if unchanged.pairing != control.pairing || unchanged.unit != control.unit {
        return Err("Slot 2 changed during the slot 1 replacement".into());
    }
    Ok(())
}

fn verify_replacement_preferences(before: &Snapshot, after: &Snapshot) -> Result<(), String> {
    let mut directory = Some(Directory::default());
    let mut config = settings::Settings::default();
    let mut resolve = |config: &mut settings::Settings, snapshot: &Snapshot, sessions: [u64; 2]| {
        let [first, second] = &snapshot.slots;
        let mut samples = [(first, sessions[0]), (second, sessions[1])]
            .map(|(slot, session)| slot.sample(&snapshot.receiver, session));
        let result = identity::reconcile(
            &mut directory,
            config,
            &mut samples,
            |_| Ok(()),
            |_| Err("Replacement unexpectedly migrated device settings".into()),
        );
        if let Some(error) = result.error {
            return Err(error);
        }
        Ok(samples.map(|sample| sample.id))
    };
    let [old, sibling] = resolve(&mut config, before, [1, 2])?;
    config.configure_device_threshold(&old, Some(0))?;
    config.alert_memory(&old).sent(settings::now());
    config
        .device_kind_overrides
        .insert(old.clone(), battery::Kind::Gamepad);

    let [replacement, current_sibling] = resolve(&mut config, after, [3, 2])?;
    if before.slots[0].endpoint_id(&before.receiver) == after.slots[0].endpoint_id(&after.receiver)
        || old == sibling
        || sibling != current_sibling
        || [old.as_str(), sibling.as_str()].contains(&replacement.as_str())
    {
        return Err("Replacement reused an endpoint or changed the sibling identity".into());
    }
    if config.threshold_for(&replacement) != config.threshold
        || config.device_alerts.contains_key(&replacement)
        || config.device_kind_overrides.contains_key(&replacement)
        || config.threshold_for(&old) != 0
        || !config
            .device_alerts
            .get(&old)
            .is_some_and(|alert| alert.latched)
        || config.device_kind_overrides.get(&old) != Some(&battery::Kind::Gamepad)
    {
        return Err("Replacement changed who owns the original device settings".into());
    }
    Ok(())
}

#[test]
fn unifying_replacement_requires_independent_identity_and_an_unchanged_sibling() {
    let snapshot = |first: u8, second: u8| Snapshot {
        receiver: "fixture".into(),
        slots: [(1, first), (2, second)].map(|(index, tag)| SlotEvidence {
            index,
            pairing: Pairing {
                wpid: 0x4069,
                serial: Some([1, 2, 3, tag]),
            },
            unit: features::UnitInfo::new(1, [9, 8, 7, tag], [0, 0x4069, 0xb045]).unwrap(),
            reading: Reading::new(
                battery::Value::reported(50),
                battery::Kind::Mouse,
                battery::Power::Battery,
            ),
            received: (settings::now(), Instant::now()),
        }),
    };
    let before = snapshot(1, 2);
    let mut after = snapshot(3, 2);
    assert!(verify_same_model_replacement(&before, &after).is_ok());
    assert!(verify_same_model_replacement(&before, &snapshot(1, 2)).is_err());
    assert!(verify_same_model_replacement(&before, &snapshot(3, 4)).is_err());
    after.slots[0].unit = before.slots[0].unit;
    assert!(verify_same_model_replacement(&before, &after).is_err());
    after = snapshot(3, 2);
    after.slots[0].unit.models[2] = 0xb062;
    assert!(verify_same_model_replacement(&before, &after).is_err());
    after = snapshot(3, 2);
    after.slots[0].pairing.serial = None;
    assert!(verify_same_model_replacement(&before, &after).is_err());
    after.slots[0].pairing.serial = before.slots[0].pairing.serial;
    assert!(verify_same_model_replacement(&before, &after).is_err());
}

fn with_hardware_receiver<T>(
    probe: impl FnOnce(&SharedReceiver, &Receiver, &AtomicU64, Instant) -> Result<T, String>,
) -> Result<T, String> {
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};

    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            // SAFETY: paired with the successful CoInitializeEx below on this same thread and the guard runs once.
            unsafe { CoUninitialize() };
        }
    }

    let metadata = device::enumerate()?;
    let inventory = enumerate_from(&metadata);
    let mut receivers = inventory
        .receivers
        .iter()
        .filter(|device| device.unifying_inventory_candidate());
    let receiver = receivers
        .next()
        .ok_or("Attach one 046D:C52B with an unambiguous short/long pair")?;
    if receivers.next().is_some() {
        return Err("Use exactly one 046D:C52B for this acceptance test".into());
    }
    // SAFETY: initializes this test thread's COM apartment, which the Apartment guard uninitializes once.
    if !unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok() {
        return Err("Could not initialize the Windows device apartment".into());
    }
    let _apartment = Apartment;
    let shared = SharedReceiver::open_unifying(receiver)?;
    let generation = AtomicU64::new(1);
    let deadline = Instant::now() + ROSTER_BUDGET;
    probe(&shared, receiver, &generation, deadline)
}

fn hardware_snapshot() -> Result<Snapshot, String> {
    with_hardware_receiver(|shared, receiver, generation, deadline| {
        let slots = scan_native_slots(shared, generation, deadline)?;
        for (index, outcome) in slots.iter().enumerate() {
            let state = match outcome {
                SlotScan::NotChecked => "not_checked",
                SlotScan::Indeterminate(_) => "indeterminate",
                SlotScan::Observed(SlotProbe::Empty) => "empty",
                SlotScan::Observed(SlotProbe::Unavailable {
                    reason: SlotUnavailable::Busy,
                    ..
                }) => "busy",
                SlotScan::Observed(SlotProbe::Unavailable {
                    reason: SlotUnavailable::Disconnected,
                    ..
                }) => "paired_unavailable",
                SlotScan::Observed(SlotProbe::Verified(_)) => "verified",
            };
            println!("slot={} state={state}", index + 1);
        }
        snapshot_from(&receiver.route.key, slots)
    })
}

fn scan_native_slots(
    shared: &SharedReceiver,
    generation: &AtomicU64,
    deadline: Instant,
) -> Result<[SlotScan; SLOT_COUNT], String> {
    scan_slots(
        generation,
        1,
        deadline,
        SLOT_BUDGET,
        |slot, slot_deadline| probe_native_slot(shared, generation, slot_deadline, slot),
    )
}

fn probe_native_slot(
    shared: &SharedReceiver,
    generation: &AtomicU64,
    deadline: Instant,
    slot: u8,
) -> Result<SlotProbe, String> {
    shared.with_channel(generation, 1, deadline, |_, channel| {
        drive(probe_slot(&channel, slot), generation, 1, deadline)
    })
}

fn snapshot_from(
    receiver: &str,
    [first, second, ..]: [SlotScan; SLOT_COUNT],
) -> Result<Snapshot, String> {
    let require_verified = |outcome, slot| match outcome {
        SlotScan::NotChecked => Err(format!(
            "Slot {slot} was not checked before the inventory deadline"
        )),
        SlotScan::Indeterminate(error) => {
            Err(format!("Slot {slot} had indeterminate evidence: {error}"))
        }
        SlotScan::Observed(probe) => verified_slot(probe, slot),
    };
    Ok(Snapshot {
        receiver: receiver.into(),
        slots: [require_verified(first, 1)?, require_verified(second, 2)?],
    })
}

async fn read_slot(channel: &Arc<HidppChannel>, slot: u8) -> Result<SlotEvidence, String> {
    verified_slot(probe_slot(channel, slot).await?, slot)
}

fn verified_slot(probe: SlotProbe, slot: u8) -> Result<SlotEvidence, String> {
    match probe {
        SlotProbe::Empty => Err(format!("Slot {slot} has no pairing")),
        SlotProbe::Unavailable { .. } => Err(format!("Slot {slot} is paired but unavailable")),
        SlotProbe::Verified(evidence) => Ok(evidence),
    }
}

async fn probe_slot(channel: &Arc<HidppChannel>, slot: u8) -> Result<SlotProbe, String> {
    probe_slot_matching(channel, slot, None).await
}

async fn probe_slot_matching(
    channel: &Arc<HidppChannel>,
    slot: u8,
    expected: Option<SlotBinding>,
) -> Result<SlotProbe, String> {
    let Some(pairing) = read_pairing(channel, slot).await? else {
        // A B5 error has no subregister. Confirm absence with a response that
        // names this slot, even if a prior B5 reply arrived after reopening.
        return match slot_ping_error(channel, slot).await? {
            Some(ErrorType::UnknownDevice) => Ok(SlotProbe::Empty),
            _ => Err(format!(
                "Slot {slot}: no slot-addressed confirmation of empty pairing"
            )),
        };
    };
    if expected.is_some_and(|binding| binding.pairing != pairing) {
        return Err("disconnected: Unifying slot pairing changed".into());
    }
    let mut peripheral = match ProtocolDevice::new(channel.clone(), slot).await {
        Ok(peripheral) => peripheral,
        Err(DeviceError::DeviceNotFound) => {
            // OpenLogi maps several receiver errors to DeviceNotFound. Check
            // the underlying ping result before treating the slot as offline.
            let reason = match slot_ping_error(channel, slot).await? {
                Some(ErrorType::Busy) => SlotUnavailable::Busy,
                Some(ErrorType::ResourceError) => SlotUnavailable::Disconnected,
                _ => return Err(format!("Slot {slot} unavailability could not be confirmed")),
            };
            if read_pairing(channel, slot).await?.as_ref() == Some(&pairing) {
                return Ok(SlotProbe::Unavailable { pairing, reason });
            }
            return Err(format!("Slot {slot} changed during the evidence capture"));
        }
        Err(error) => return Err(format!("Slot {slot} did not negotiate HID++ 2.x: {error}")),
    };
    let feature = peripheral
        .root()
        .get_feature(DeviceInformationFeature::ID)
        .await
        .map_err(|error| error.to_string())?
        .filter(|feature| feature.version >= 1)
        .ok_or_else(|| format!("Slot {slot} does not provide a Unit ID feature"))?;
    let unit_feature = peripheral.add_feature::<DeviceInformationFeature>(feature.index);
    let read_unit = || async {
        let info = unit_feature
            .get_device_info()
            .await
            .map_err(|error| error.to_string())?;
        // Feature 0x0003 packs the model PIDs in ascending transport-bit order.
        let transports = info.transport.bits();
        let equad = DeviceTransport::E_QUAD.bits();
        let index = (transports & (equad - 1)).count_ones() as usize;
        if !info.transport.contains(DeviceTransport::E_QUAD)
            || transports.count_ones() as usize > info.model_id.len()
            || info.model_id[index] != pairing.wpid
        {
            return Err(format!(
                "Slot {slot} live eQuad PID disagrees with its pairing WPID"
            ));
        }
        Ok(features::UnitInfo::new(
            feature.version,
            info.unit_id,
            info.model_id,
        ))
    };
    let unit = read_unit()
        .await?
        .ok_or_else(|| format!("Slot {slot} did not return a valid Unit ID"))?;
    if expected.is_some_and(|binding| binding.unit != unit) {
        return Err("disconnected: Unifying slot Unit changed".into());
    }

    let cached = features::CachedDevice::initialize(channel.clone(), slot).await?;
    if cached.read_unit().await? != Some(unit) {
        return Err(format!(
            "Slot {slot} Unit changed during capability discovery"
        ));
    }
    let reading = cached.read_battery().await?;
    let received = (settings::now(), Instant::now());
    if read_unit().await? != Some(unit) {
        return Err(format!("Slot {slot} Unit changed during the battery read"));
    }
    if read_pairing(channel, slot).await?.as_ref() != Some(&pairing) {
        return Err(format!("Slot {slot} changed during the evidence capture"));
    }
    if reading.percent().is_none() {
        return Err(format!(
            "Slot {slot} did not report an exact battery percentage"
        ));
    }
    Ok(SlotProbe::Verified(SlotEvidence {
        index: slot,
        pairing,
        unit,
        reading,
        received,
    }))
}

fn wait_for_hardware_action(prompt: &str, timeout: Duration) -> Result<(), String> {
    println!("{prompt}");
    let (answer, input) = std::sync::mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let _ = answer.send(std::io::stdin().read_line(&mut String::new()));
    });
    let received = input
        .recv_timeout(timeout)
        .map_err(|_| "No confirmation received before the hardware test deadline")?;
    if received.map_err(|error| error.to_string())? == 0 {
        return Err("This hardware test requires an interactive terminal".into());
    }
    Ok(())
}

fn report(snapshot: &Snapshot) {
    for slot in &snapshot.slots {
        println!(
            "slot={} wpid={:04x} percent={} pairing_serial_present={} pairing_serial_matches_unit={}",
            slot.index,
            slot.pairing.wpid,
            slot.reading
                .percent()
                .expect("slot acceptance requires an exact percentage"),
            slot.pairing.serial.is_some(),
            slot.pairing.serial == Some(slot.unit.id),
        );
    }
}

#[test]
#[ignore = "Hardware acceptance: requires one Unifying C52B and two awake HID++ 2.x devices in slots 1 and 2"]
fn hardware_unifying_pairing_and_unit_evidence() -> Result<(), String> {
    let before = hardware_snapshot()?;
    report(&before);
    if std::env::var("POWERDOCK_UNIFYING_REPLACEMENT").as_deref() == Ok("1") {
        wait_for_hardware_action(
            "Replace slot 1 with a same-model device using the vendor utility. Wake both devices and press Enter within 55 seconds.",
            Duration::from_secs(55),
        )?;
        let after = hardware_snapshot()?;
        report(&after);
        verify_same_model_replacement(&before, &after)?;
        verify_replacement_preferences(&before, &after)?;
        println!("slot1_changed=true slot2_unchanged=true preferences_isolated=true");
    }
    Ok(())
}

#[test]
#[ignore = "Hardware acceptance: runs real monitor workers for two verified C52B slots"]
fn hardware_unifying_worker_observations() -> Result<(), String> {
    use crate::monitor::slot_acceptance::SlotMonitor;

    let (devices, [first, second]) =
        with_hardware_receiver(|shared, receiver, generation, deadline| {
            let slots = scan_native_slots(shared, generation, deadline)?;
            let Snapshot {
                slots: [first, second],
                ..
            } = snapshot_from(&receiver.route.key, slots)?;
            Ok((
                vec![first.device_for(receiver)?, second.device_for(receiver)?],
                [first, second],
            ))
        })?;
    let ids: Vec<_> = devices.iter().map(|device| device.id.clone()).collect();
    let mut monitor = SlotMonitor::new();
    let catalog = monitor.replace_slots(devices)?;
    if catalog.len() != 2
        || !catalog
            .iter()
            .all(|candidate| candidate.scheduling == "active")
    {
        return Err("Both verified slots must receive monitoring places".into());
    }
    for (id, slot) in ids.iter().zip([first, second]) {
        let initial_percent = slot.reading.percent().ok_or("No scan-stage percentage")?;
        let sample = monitor.wait_sample(id, |sample| {
            sample.identity == slot.unit.evidence()
                && sample
                    .result
                    .as_ref()
                    .is_ok_and(|reading| reading.connected && reading.percent().is_some())
        })?;
        let percent = sample
            .result
            .ok()
            .and_then(|reading| reading.percent())
            .ok_or("The worker returned no percentage")?;
        println!(
            "slot={} scan_percent={initial_percent} worker_percent={percent}",
            slot.index
        );
    }
    Ok(())
}

#[test]
#[ignore = "Hardware acceptance: requires one Unifying C52B and two devices in slots 1 and 2"]
fn hardware_unifying_sleep_and_wake() -> Result<(), String> {
    let before = hardware_snapshot()?;
    wait_for_hardware_action(
        "Let slot 1 sleep or switch it off. Keep slot 2 awake and press Enter within five minutes.",
        Duration::from_secs(300),
    )?;
    let prior = &before;
    with_hardware_receiver(|shared, receiver, generation, deadline| {
        if receiver.route.key != prior.receiver {
            return Err("Use the same receiver throughout the test".into());
        }
        match probe_native_slot(
            shared,
            generation,
            deadline.min(Instant::now() + SLOT_BUDGET),
            1,
        )? {
            SlotProbe::Unavailable {
                pairing,
                reason: SlotUnavailable::Disconnected,
            } if pairing == prior.slots[0].pairing => {}
            SlotProbe::Unavailable {
                reason: SlotUnavailable::Busy,
                ..
            } => {
                return Err("Receiver busy. The sleep check needs a disconnected report".into());
            }
            _ => return Err("Slot 1 did not retain its pairing while unreachable".into()),
        }
        let sibling = verified_slot(
            probe_native_slot(
                shared,
                generation,
                deadline.min(Instant::now() + SLOT_BUDGET),
                2,
            )?,
            2,
        )?;
        if sibling.pairing != prior.slots[1].pairing || sibling.unit != prior.slots[1].unit {
            return Err("Slot 2 changed while slot 1 was unreachable".into());
        }
        Ok(())
    })?;
    wait_for_hardware_action(
        "Wake both devices and press Enter within 55 seconds.",
        Duration::from_secs(55),
    )?;
    let after = hardware_snapshot()?;
    if before.receiver != after.receiver
        || before
            .slots
            .iter()
            .zip(&after.slots)
            .any(|(before, after)| before.pairing != after.pairing || before.unit != after.unit)
    {
        return Err("Pairing or Unit changed across the sleep and wake sequence".into());
    }
    println!("slot1_paired_unreachable=true slot2_readable=true slot1_awake_same_unit=true");
    Ok(())
}
