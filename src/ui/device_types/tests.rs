use super::*;
use crate::identity::{self, Evidence};

fn app() -> App {
    let mut app = crate::ui::observation_contract_tests::app();
    app.demo = false;
    app
}

#[test]
fn ignored_device_is_persistent_exact_identity_and_failed_save_keeps_it_visible() {
    let mut current = app();
    let first = sample(
        "ignore-a",
        1,
        Evidence::Strong("physical-a".into()),
        Kind::Mouse,
        10,
    );
    let second = sample(
        "ignore-b",
        2,
        Evidence::Strong("physical-b".into()),
        Kind::Mouse,
        40,
    );
    let _active = observe(&mut current, vec![first.clone(), second.clone()]);
    let id = current
        .devices
        .iter()
        .find(|device| {
            device
                .last
                .as_ref()
                .and_then(|(reading, _)| reading.percent())
                == Some(10)
        })
        .unwrap()
        .id
        .clone();
    let token = state(&current, &id)["token"].as_str().unwrap().to_owned();
    let request = || {
        serde_json::from_value(serde_json::json!({"id":id,"token":token,"ignored":true})).unwrap()
    };
    assert!(
        current
            .configure_ignored_device(request(), |_| Err("disk full".into()))
            .is_err()
    );
    assert_eq!(current.devices.len(), 2);
    assert!(current.config.ignored_devices.is_empty());
    current
        .configure_ignored_device(request(), |_| Ok(()))
        .unwrap();
    assert_eq!(current.devices.len(), 1);
    assert_ne!(current.selected.as_ref(), Some(&id));
    assert!(current.config.ignored_devices.contains_key(&id));
    let mut restarted = app();
    restarted.config =
        serde_json::from_slice(&serde_json::to_vec(&current.config).unwrap()).unwrap();
    let _restarted = observe(&mut restarted, vec![first, second]);
    let visible = restarted.device_snapshot(false, settings::now());
    assert_eq!(
        visible.len(),
        1,
        "same-name peer must remain visible after restart"
    );
    assert_ne!(visible[0]["id"].as_str(), Some(id.as_str()));
    restarted
        .configure_ignored_device(
            serde_json::from_value(serde_json::json!({"id":id,"ignored":false})).unwrap(),
            |_| Ok(()),
        )
        .unwrap();
    assert_eq!(restarted.device_snapshot(false, settings::now()).len(), 2);
}

fn sample(id: &str, worker: u64, proof: Evidence, kind: Kind, percent: u8) -> battery::Sample {
    battery::Sample {
        id: id.into(),
        name: "Same device name".into(),
        source: Source::HidStandard,
        evidence_scope: battery::EvidenceScope::Endpoint,
        kind,
        connection: Some(true),
        at: settings::now(),
        clock: Instant::now(),
        identity: proof,
        identity_endpoint: None,
        session: worker,
        reader_epoch: 1,
        connection_epoch: 0,
        value_observation: None,
        components: vec![],
        result: Ok(Reading::new(
            battery::Value::reported(percent),
            kind,
            battery::Power::Battery,
        )),
    }
}

fn publish(app: &App, devices: Vec<battery::Sample>) -> (u64, u64) {
    let mut slot = app.latest.lock().unwrap();
    let snapshot = Snapshot {
        generation: app.generation.load(Ordering::Acquire),
        identity_revision: slot.as_ref().map_or(0, |state| state.identity_revision),
        devices,
        catalog: vec![],
        error: None,
    };
    let version = snapshot.identity_version();
    *slot = Some(snapshot);
    version
}

fn observe(app: &mut App, mut samples: Vec<battery::Sample>) -> Vec<Arc<AtomicU64>> {
    let active = samples
        .iter()
        .map(|s| app.controls.register_sample(s))
        .collect();
    let identity_version = publish(app, samples.clone());
    let identities = identity::reconcile(
        &mut app.directory,
        &mut app.config,
        &mut samples,
        |_| Ok(()),
        |_| Ok(()),
    );
    battery::retain_preferred_samples(&mut samples, settings::now());
    app.reconcile_device_types(&samples, &identities.blocked_device_kinds, identity_version);
    app.devices = samples
        .into_iter()
        .map(|sample| {
            let old = app.devices.iter().find(|device| device.id == sample.id);
            Tracked::update(sample, old)
        })
        .collect();
    app.select_current();
    active
}

fn state(app: &App, id: &str) -> serde_json::Value {
    let device = app.devices.iter().find(|device| device.id == id).unwrap();
    app.device_kind_state(device, settings::now())
}

fn request(id: &str, token: &str, choice: &str) -> SetDeviceKind {
    SetDeviceKind {
        id: id.into(),
        token: token.into(),
        choice: choice.into(),
    }
}

#[test]
fn local_fallback_keeps_saved_type_without_granting_it_to_the_private_protocol() {
    let mut app = app();
    let proof = Evidence::Strong("local-fallback-container".into());
    let original = sample("windows-device", 1, proof.clone(), Kind::Mouse, 10);
    app.config
        .device_kind_overrides
        .insert(original.id.clone(), Kind::Headset);
    let _original = observe(&mut app, vec![original.clone()]);
    assert_eq!(state(&app, &original.id)["choice"], "headset");

    let mut fallback = sample("local-worker", 2, proof, Kind::Mouse, 10);
    fallback.source = Source::Windows;
    fallback.identity_endpoint = Some(original.id.clone());
    let _fallback = observe(&mut app, vec![fallback]);
    assert_eq!(app.devices.len(), 1);
    assert_eq!(state(&app, &original.id)["choice"], "headset");
    assert_eq!(state(&app, &original.id)["connection_only"], false);
    assert_eq!(
        app.latest.lock().unwrap().as_ref().unwrap().devices[0].id,
        "local-worker"
    );

    let mut private = sample(
        "local-worker",
        2,
        Evidence::Route("local-worker".into()),
        Kind::Mouse,
        37,
    );
    private.source = Source::LocalHid;
    let _private = observe(&mut app, vec![private]);
    assert_eq!(app.devices.len(), 1);
    assert_eq!(state(&app, "local-worker")["choice"], "auto");
    assert_eq!(state(&app, "local-worker")["connection_only"], true);
    assert_eq!(
        app.config.device_kind_overrides[&original.id],
        Kind::Headset
    );
}

#[test]
fn changed_fallback_endpoint_invalidates_a_pending_type_save() {
    let mut app = app();
    let original = sample(
        "local-worker",
        1,
        Evidence::Strong("container".into()),
        Kind::Mouse,
        10,
    );
    let _active = observe(&mut app, vec![original.clone()]);
    let initial = state(&app, &original.id);
    let mut changed = original.clone();
    changed.identity_endpoint = Some("different-fallback".into());
    app.latest
        .lock()
        .unwrap()
        .as_mut()
        .unwrap()
        .update_sample(changed);
    assert_eq!(
        app.configure_device_kind(
            request(&original.id, initial["token"].as_str().unwrap(), "headset"),
            |_| unreachable!(),
        ),
        Err(DeviceKindError::Unavailable)
    );
}

#[test]
fn saved_type_orders_and_labels_the_device_and_survives_a_verified_transport_change() {
    let mut app = app();
    let proof = Evidence::Strong("physical-one".into());
    let first = sample("bluetooth-one", 1, proof.clone(), Kind::Other, 10);
    let peer = sample("same-name-peer", 2, Evidence::Unverified, Kind::Gamepad, 80);
    app.config.sort_by = settings::SortBy::Type;
    let _active = observe(&mut app, vec![first.clone(), peer.clone()]);
    assert_eq!(
        app.device_snapshot(false, settings::now())[0]["id"],
        peer.id
    );

    let before = state(&app, &first.id);
    assert_eq!(before["choice"], "auto");
    assert_eq!(before["connection_only"], false);
    app.configure_device_kind(
        request(&first.id, before["token"].as_str().unwrap(), "headset"),
        |next| {
            assert_eq!(next.device_kind_overrides[&first.id], Kind::Headset);
            Ok(())
        },
    )
    .unwrap();
    let rows = app.device_snapshot(false, settings::now());
    assert_eq!(rows[0]["id"], first.id);
    assert_eq!(rows[0]["kind"], "other");
    assert_eq!(rows[0]["display_kind"], "headset");
    assert_eq!(rows[1]["display_kind"], "gamepad");
    assert_eq!(app.tray_device_icon(settings::now()).kind, Kind::Headset);
    let device = app
        .devices
        .iter()
        .find(|device| device.id == first.id)
        .unwrap();
    let reading = device.reading(settings::now()).unwrap();
    assert_eq!(reading.kind, Kind::Other);
    assert_eq!(app.device_icon(device, reading).kind, Kind::Headset);

    let redetected = sample(&first.id, 1, proof.clone(), Kind::Mouse, 10);
    observe(&mut app, vec![redetected, peer]);
    assert_eq!(state(&app, &first.id)["token"], before["token"]);
    assert_eq!(
        app.device_snapshot(false, settings::now())[0]["kind"],
        "mouse"
    );
    assert_eq!(app.tray_device_icon(settings::now()).kind, Kind::Headset);

    let mut restarted = crate::ui::observation_contract_tests::app();
    restarted.demo = false;
    restarted.config = serde_json::from_value(serde_json::to_value(&app.config).unwrap()).unwrap();
    restarted.directory =
        serde_json::from_value(serde_json::to_value(&app.directory).unwrap()).unwrap();
    let _active = observe(
        &mut restarted,
        vec![sample("usb-one", 4, proof, Kind::Mouse, 10)],
    );
    let restored = state(&restarted, &first.id);
    assert_eq!(restored["choice"], "headset");
    restarted
        .configure_device_kind(
            request(&first.id, restored["token"].as_str().unwrap(), "auto"),
            |next| {
                assert!(!next.device_kind_overrides.contains_key(&first.id));
                Ok(())
            },
        )
        .unwrap();
    assert_eq!(
        restarted.tray_device_icon(settings::now()).kind,
        Kind::Mouse
    );
}

#[test]
fn temporary_type_survives_a_pending_read_but_ends_at_disconnect_or_replacement() {
    let mut app = app();
    let first = sample(
        "receiver",
        1,
        Evidence::Route("slot".into()),
        Kind::Mouse,
        40,
    );
    let _active = observe(&mut app, vec![first.clone()]);
    let initial = state(&app, &first.id);
    assert_eq!(initial["connection_only"], true);
    let token = initial["token"].as_str().unwrap();
    app.configure_device_kind(request(&first.id, token, "other"), |_| {
        panic!("a route-only preference must stay in memory")
    })
    .unwrap();
    assert_eq!(state(&app, &first.id)["choice"], "other");
    assert_eq!(app.tray_device_icon(settings::now()).kind, Kind::Other);
    let mut pending = first.clone();
    pending.connection = None;
    pending.result = Err(ReadError::pending());
    observe(&mut app, vec![pending.clone()]);
    assert_eq!(state(&app, &first.id)["choice"], "other");

    pending.connection = Some(false);
    pending.result = Err(ReadError::new(
        Failure::Disconnected,
        "fixture disconnected",
    ));
    observe(&mut app, vec![pending]);
    let _active = observe(&mut app, vec![first.clone()]);
    let reconnected = state(&app, &first.id);
    assert_ne!(reconnected["token"], token);
    assert_eq!(reconnected["choice"], "auto");
    assert_eq!(
        app.configure_device_kind(request(&first.id, token, "headset"), |_| unreachable!()),
        Err(DeviceKindError::Unavailable)
    );
    app.configure_device_kind(
        request(&first.id, reconnected["token"].as_str().unwrap(), "headset"),
        |_| unreachable!(),
    )
    .unwrap();
    observe(
        &mut app,
        vec![sample(&first.id, 2, first.identity, Kind::Mouse, 60)],
    );
    assert_eq!(app.tray_device_icon(settings::now()).kind, Kind::Mouse);
    assert!(app.config.device_kind_overrides.is_empty());
}

#[test]
fn a_unit_first_seen_on_an_unproven_route_does_not_inherit_a_temporary_type() {
    let mut app = app();
    let first = sample(
        "receiver",
        1,
        Evidence::Route("slot".into()),
        Kind::Mouse,
        40,
    );
    let _active = observe(&mut app, vec![first.clone()]);
    let initial = state(&app, &first.id);
    app.configure_device_kind(
        request(&first.id, initial["token"].as_str().unwrap(), "headset"),
        |_| unreachable!(),
    )
    .unwrap();
    observe(
        &mut app,
        vec![sample(
            &first.id,
            1,
            Evidence::Unit("new-unit".into()),
            Kind::Mouse,
            60,
        )],
    );
    assert_eq!(app.devices[0].id, "new-unit");
    assert_eq!(state(&app, "new-unit")["choice"], "auto");
    assert!(app.config.device_kind_overrides.is_empty());
}

#[test]
fn invalid_request_and_failed_write_leave_the_previous_type_in_effect() {
    let mut app = app();
    let first = sample(
        "device",
        1,
        Evidence::Strong("physical".into()),
        Kind::Mouse,
        10,
    );
    let _active = observe(&mut app, vec![first.clone()]);
    let before = state(&app, &first.id);
    let token = before["token"].as_str().unwrap();
    app.configure_device_kind(request(&first.id, token, "keyboard"), |_| Ok(()))
        .unwrap();
    assert_eq!(
        app.configure_device_kind(request(&first.id, token, "mouse"), |_| Err("disk".into())),
        Err(DeviceKindError::Save("disk".into()))
    );
    assert_eq!(
        app.configure_device_kind(request(&first.id, token, "unsupported"), |_| unreachable!()),
        Err(DeviceKindError::Unavailable)
    );
    assert_eq!(app.config.device_kind_overrides[&first.id], Kind::Keyboard);
    assert_eq!(state(&app, &first.id)["choice"], "keyboard");
}

#[test]
fn coalesced_disconnect_ends_temporary_choice_and_invalidates_an_open_menu() {
    let mut app = app();
    let mut device = sample(
        "receiver",
        1,
        Evidence::Route("slot".into()),
        Kind::Mouse,
        40,
    );
    let _active = observe(&mut app, vec![device.clone()]);
    let initial = state(&app, &device.id);
    let token = initial["token"].as_str().unwrap();
    app.configure_device_kind(request(&device.id, token, "headset"), |_| unreachable!())
        .unwrap();

    // Only the reconnected sample reaches the UI.
    device.connection_epoch += 1;
    publish(&app, vec![device.clone()]);
    assert_eq!(
        app.configure_device_kind(request(&device.id, token, "keyboard"), |_| unreachable!()),
        Err(DeviceKindError::Unavailable)
    );
    observe(&mut app, vec![device.clone()]);
    let live = state(&app, &device.id);
    assert_eq!(live["choice"], "auto");
    assert_ne!(live["token"], token);
}

#[test]
fn current_monitor_state_rejects_a_save_from_a_stale_card() {
    let mut app = app();
    let device = sample(
        "device",
        1,
        Evidence::Strong("physical".into()),
        Kind::Mouse,
        10,
    );
    let active = observe(&mut app, vec![device.clone()]);
    let initial = state(&app, &device.id);
    let token = initial["token"].as_str().unwrap();
    assert_eq!(initial["connection_only"], false);

    publish(&app, vec![]);
    assert_eq!(
        app.configure_device_kind(request(&device.id, token, "headset"), |_| unreachable!()),
        Err(DeviceKindError::Unavailable)
    );

    // A receiver may report a different unit before the card is reconciled.
    let mut changed = device.clone();
    changed.identity = Evidence::Unit("replacement".into());
    publish(&app, vec![device.clone()]);
    app.latest
        .lock()
        .unwrap()
        .as_mut()
        .unwrap()
        .update_sample(changed);
    assert_eq!(
        app.configure_device_kind(request(&device.id, token, "headset"), |_| unreachable!()),
        Err(DeviceKindError::Unavailable)
    );

    // A retired worker can also still have an entry in the monitor's latest snapshot.
    publish(&app, vec![device.clone()]);
    active[0].fetch_add(1, Ordering::AcqRel);
    assert_eq!(
        app.configure_device_kind(request(&device.id, token, "headset"), |_| unreachable!()),
        Err(DeviceKindError::Unavailable)
    );
    assert!(app.config.device_kind_overrides.is_empty());
}

#[test]
fn identity_change_on_a_peer_invalidates_a_save_to_the_old_canonical_id() {
    let mut app = app();
    let mut first = sample("a", 1, Evidence::Strong("wired".into()), Kind::Mouse, 10);
    let peer = sample("z", 2, Evidence::Unit("z".into()), Kind::Mouse, 50);
    let _active = observe(&mut app, vec![first.clone(), peer.clone()]);
    let initial = state(&app, &first.id);
    app.configure_device_kind(
        request(&first.id, initial["token"].as_str().unwrap(), "keyboard"),
        |_| Ok(()),
    )
    .unwrap();
    let stale = state(&app, &peer.id);
    assert_eq!(stale["connection_only"], false);

    first.identity = peer.identity.clone();
    app.latest
        .lock()
        .unwrap()
        .as_mut()
        .unwrap()
        .update_sample(first.clone());
    assert_eq!(
        app.configure_device_kind(
            request(&peer.id, stale["token"].as_str().unwrap(), "headset"),
            |_| unreachable!(),
        ),
        Err(DeviceKindError::Unavailable)
    );

    let _active = observe(&mut app, vec![first.clone(), peer]);
    let current = state(&app, &first.id);
    app.configure_device_kind(
        request(&first.id, current["token"].as_str().unwrap(), "headset"),
        |next| {
            assert_eq!(next.device_kind_overrides[&first.id], Kind::Headset);
            Ok(())
        },
    )
    .unwrap();
}
