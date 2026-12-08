use super::*;
use crate::adapters::local_hid::{
    self,
    tests::{binding, unknown},
};

#[test]
fn local_profiles_add_brands_as_data_and_revoke_only_the_changed_binding() {
    let devices = [unknown("brand-one"), unknown("brand-two")];
    let mut policy = settings::ProviderPreferences {
        local_profiles: devices.iter().map(binding).collect(),
        ..Default::default()
    };
    let targets = assemble_targets(&devices, vec![], |_, _| vec![], vec![], &policy);
    assert_eq!(targets.len(), 2);
    let controls = Controls::new(policy.clone());
    let mut registrations = Vec::new();
    for (index, target) in targets.iter().enumerate() {
        assert_eq!(target.sample().source, Source::LocalHid);
        assert!(matches!(target.sample().identity, Evidence::Route(_)));
        let epoch = Arc::new(AtomicU64::new(1));
        let (wake, _) = mpsc::sync_channel(1);
        controls.0.lock().unwrap().workers.push(Registration {
            id: target.id(),
            session: index as u64 + 1,
            epoch: Arc::downgrade(&epoch),
            target: Arc::new(target.clone()),
            wake,
        });
        registrations.push(epoch);
    }
    policy.local_profiles[0].name = "Updated name".into();
    let affected = controls.apply(policy.clone());
    assert_eq!(affected, vec![targets[0].id()]);
    assert_eq!(registrations[0].load(Ordering::Acquire), 2);
    assert_eq!(registrations[1].load(Ordering::Acquire), 1);
    assert!(!controls.accepts(&targets[0].id(), 1, 1));
    assert!(controls.accepts(&targets[1].id(), 2, 1));
    policy.local_profiles.remove(0);
    assert_eq!(
        assemble_targets(&devices, vec![], |_, _| vec![], vec![], &policy).len(),
        1
    );
    policy.disabled_readers.insert(settings::Reader::LocalHid);
    assert!(assemble_targets(&devices, vec![], |_, _| vec![], vec![], &policy).is_empty());
}

#[test]
fn local_profile_diagnostics_explain_stale_descriptor_and_reader_policy() {
    let metadata = unknown("diagnostic");
    let profile = binding(&metadata);
    assert!(profile.matches(&metadata));
    let mut altered = metadata.clone();
    altered.feature_bytes = 1;
    assert!(local_hid::enumerate_from(&[altered], &[profile]).is_empty());
}

#[test]
fn local_composites_keep_windows_metadata_and_event_wakes() {
    let metadata = unknown("local-windows-events");
    let container = metadata.container.clone().unwrap();
    let policy = settings::ProviderPreferences {
        local_profiles: vec![binding(&metadata)],
        ..Default::default()
    };
    let targets = assemble_targets(
        &[metadata],
        vec![system::Peripheral::test_paired(&container, true)],
        |_, _| vec![],
        vec![],
        &policy,
    );
    assert_eq!(targets.len(), 1);
    let target = &targets[0];
    assert!(matches!(target, Target::Local(t) if t.windows.is_some()));
    assert!(crate::monitor::windows_peripheral(target).is_some());
    assert!(crate::monitor::metadata_wake(
        target,
        &Some(vec![container])
    ));
    assert!(!crate::monitor::metadata_wake(
        target,
        &Some(vec!["unrelated".into()])
    ));
    let mut reader = crate::monitor::reader::Reader::with_local_subscription(
        vendor_status::Session::with_test_report(
            vendor_status::Protocol::RapooVt9Pro1k,
            &[0xbb, 0xb0, 0x42, 0x40, 6, 1, 37],
        ),
    );
    // A possible fallback may do I/O, so this composite must retain the gate.
    assert!(!reader.has_vendor_subscription(target));
    assert_eq!(
        reader.status_valid_for(Source::LocalHid),
        Some(vendor_status::STATUS_VALID_FOR)
    );
    let mut sample = target.sample();
    let reading = reader
        .read(target, &mut sample, &AtomicU64::new(1), 1, &policy)
        .unwrap();
    assert_eq!(reading.percent(), Some(37));
    assert_eq!(sample.source, Source::LocalHid);
    assert!(matches!(sample.identity, Evidence::Route(_)));
    assert!(sample.identity_endpoint.is_none());
}
