use super::*;
use crate::battery::Power;

pub(crate) fn unknown(container: &str) -> device::Device {
    let mut device =
        vendor_status::tests::endpoint(vendor_status::Protocol::RapooVt9Pro1k, container);
    device.vendor_id = 0xabcd;
    device.product_id = 0x1234;
    device.product = "Second brand mouse".into();
    device
}

pub(crate) fn binding(device: &device::Device) -> LocalProfile {
    prepare(
        std::slice::from_ref(device),
        &[],
        &interface_id(device),
        None,
        None,
        None,
    )
    .unwrap()
}

#[test]
fn unique_template_binds_exact_instance_without_vendor_code() {
    let first = unknown("first-brand");
    let mut second = unknown("second-brand");
    second.vendor_id = 0xbcde;
    second.product_id = 0x5678;
    second.product = "Third brand mouse".into();
    let profiles = vec![binding(&first), binding(&second)];
    let endpoints = enumerate_from(&[first.clone(), second], &profiles);
    assert_eq!(endpoints.len(), 2);
    assert_eq!(endpoints[0].profile.template, endpoints[1].profile.template);
    assert_ne!(endpoints[0].id(), endpoints[1].id());
    let mut changed = first.clone();
    changed.input_bytes += 1;
    assert!(!profiles[0].matches(&changed));
    changed = first.clone();
    changed.path = crate::settings::wide("different-interface");
    assert!(!profiles[0].matches(&changed));
    changed = first;
    changed.container = Some("different-container".into());
    assert!(!profiles[0].matches(&changed));
}

#[test]
fn ambiguous_output_templates_require_selection_and_never_choose_by_percent() {
    let mut device = unknown("output");
    device.usage = 1;
    device.input_bytes = 64;
    device.output_bytes = 64;
    let args = || {
        prepare(
            std::slice::from_ref(&device),
            &[],
            &interface_id(&device),
            None,
            None,
            None,
        )
    };
    assert_eq!(args().unwrap_err().0, "ambiguous_template");
    assert!(
        prepare(
            std::slice::from_ref(&device),
            &[],
            &interface_id(&device),
            Some(Template::SteelseriesAerox),
            Some("Custom name".into()),
            None
        )
        .is_ok()
    );
    assert_eq!(
        prepare(
            std::slice::from_ref(&device),
            &[],
            &interface_id(&device),
            Some(Template::RapooBb7),
            None,
            None
        )
        .unwrap_err()
        .0,
        "template_mismatch"
    );
}

#[test]
fn compiled_profiles_missing_containers_and_duplicate_routes_are_not_local_candidates() {
    let known = vendor_status::tests::endpoint(vendor_status::Protocol::RapooVt9Pro1k, "known");
    assert_eq!(
        prepare(
            std::slice::from_ref(&known),
            &[],
            &interface_id(&known),
            None,
            None,
            None
        )
        .unwrap_err()
        .0,
        "compiled_profile_exists"
    );
    let mut missing = unknown("missing");
    missing.container = None;
    assert!(candidates(&missing).is_empty());
    let profile = binding(&unknown("unique"));
    assert!(!valid_profiles(&[profile.clone(), profile]));
    let duplicate = unknown("duplicate");
    assert_eq!(
        prepare(
            &[duplicate.clone(), duplicate.clone()],
            &[],
            &interface_id(&duplicate),
            None,
            None,
            None
        )
        .unwrap_err()
        .0,
        "interface_not_found"
    );
}

#[test]
fn local_configuration_is_data_only_and_roundtrips_with_settings() {
    let profile = binding(&unknown("persisted"));
    let mut config = crate::settings::Settings::default();
    config.providers.local_profiles.push(profile.clone());
    assert!(config.providers.valid());
    let encoded = serde_json::to_value(&config).unwrap();
    let decoded: crate::settings::Settings = serde_json::from_value(encoded).unwrap();
    assert_eq!(decoded.providers.local_profiles, vec![profile.clone()]);
    let mut value = serde_json::to_value(&profile).unwrap();
    value["req_hex"] = serde_json::json!("00");
    assert!(serde_json::from_value::<LocalProfile>(value).is_err());
    let empty = serde_json::to_value(crate::settings::ProviderPreferences::default()).unwrap();
    assert!(empty.get("local_profiles").is_none());
}

#[test]
fn profile_validation_rejects_bad_names_limits_and_inconsistent_descriptors() {
    let profile = binding(&unknown("validation"));
    let mut bad = profile.clone();
    bad.name = "bad\nname".into();
    assert!(!bad.valid());
    bad = profile.clone();
    bad.fingerprint.input_bytes = 64;
    assert!(!bad.valid());
    let oversized: Vec<_> = (0..=MAX_PROFILES)
        .map(|index| binding(&unknown(&format!("limit-{index}"))))
        .collect();
    assert!(!valid_profiles(&oversized));
    let mut disabled = profile;
    disabled.enabled = false;
    assert!(enumerate_from(&[unknown("validation")], &[disabled]).is_empty());
}

#[test]
fn output_templates_reuse_codecs_and_keep_unverified_power_unknown() {
    let template = Template::SteelseriesAerox;
    let request = template.request(64).unwrap();
    assert_eq!(&request[..3], &[0, 0x92, 0]);
    let mut frame = vec![0; 64];
    frame[1] = 0x92;
    frame[2] = 37;
    let reading = template.parse(&frame).unwrap().unwrap();
    assert_eq!(reading.value.percent(), Some(37));
    assert_eq!(reading.power, Power::Unknown);
    frame[1] = 0xd2;
    assert!(template.parse(&frame).unwrap().is_none());
    frame[1] = 0x92;
    frame[2] = 127;
    assert!(template.parse(&frame).is_err());
    assert!(Template::RapooBb7.request(7).is_err());
}

#[test]
fn local_a7_reply_errors_preserve_soft_busy_and_invalid_reply_codes() {
    use crate::battery::Failure;

    let mut frame = [0; 64];
    frame[..10].copy_from_slice(&[0x4d, 1, 1, 1, 0, 9, 0, 0, 0xff, 0]);
    let error = Template::MchoseA7.parse(&frame).unwrap_err();
    assert_eq!(error.code(), Failure::Busy);
    assert!(error.code().soft());
    assert_eq!(
        error.to_string(),
        rust_i18n::t!("Status028", locale = "zh-CN")
    );

    frame[6] = 1;
    let error = Template::MchoseA7.parse(&frame).unwrap_err();
    assert_eq!(error.code(), Failure::InvalidReply);
    assert!(!error.code().soft());
}

#[test]
fn local_steelseries_templates_preserve_all_existing_command_layout_pairs() {
    for (template, pid) in [
        (Template::SteelseriesAerox, 0x1892),
        (Template::SteelseriesAeroxWireless, 0x1890),
        (Template::SteelseriesRival, 0x1880),
    ] {
        let metadata = steelseries::tests::interface("template-regression", pid);
        let native = steelseries::profile(&metadata).unwrap();
        assert_eq!(
            template.request(65).unwrap(),
            steelseries::request(native, 65).unwrap()
        );
        let mut frame = vec![0; 65];
        frame[1] = native.command;
        frame[if pid == 0x1880 { 3 } else { 2 }] = 37;
        let expected = steelseries::parse(native, &frame)
            .unwrap()
            .unwrap()
            .percent();
        assert_eq!(template.parse(&frame).unwrap().unwrap().percent(), expected);
    }
}
