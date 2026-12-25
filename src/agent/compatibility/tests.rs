use super::*;

#[test]
fn local_mapping_diagnostics_show_interface_candidates_and_exact_binding_state() {
    use crate::adapters::local_hid::tests::{binding, unknown};
    let metadata = unknown("local-inventory");
    let mut policy = ProviderPreferences {
        local_profiles: vec![binding(&metadata)],
        ..Default::default()
    };
    let report = inventory_with(
        std::slice::from_ref(&metadata),
        reply(policy.clone()),
        |_| Ok(None),
    );
    let item = &report["interfaces"][0];
    assert_eq!(item["interface_id"], local_hid::interface_id(&metadata));
    assert_eq!(item["local_templates"], json!(["rapoo_bb7"]));
    assert_eq!(item["local_profile"]["descriptor_matches"], true);
    assert_eq!(item["local_profile"]["reader_enabled"], true);
    assert_eq!(report["battery_protocol_queried"], false);
    policy.disabled_readers.insert(Reader::LocalHid);
    let mut changed = metadata;
    changed.feature_bytes = 1;
    let report = inventory_with(&[changed], reply(policy), |_| Ok(None));
    let item = &report["interfaces"][0];
    assert_eq!(item["local_profile"]["descriptor_matches"], false);
    assert_eq!(item["local_profile"]["reader_enabled"], false);
}

fn reply(policy: ProviderPreferences) -> (Value, i32) {
    (
        json!({"ok":true,"data":{"preferences":policy,"configuration_generation":7}}),
        0,
    )
}
fn mouse(pid: u16, wired: bool) -> Device {
    Device {
        path: "private-device-path\0".encode_utf16().collect(),
        container: Some("private-container".into()),
        product: "private-product-name".into(),
        vendor_id: 0x3837,
        product_id: pid,
        usage_page: 0xff01,
        usage: if pid == 0x4031 { 1 } else { 0x10 },
        input_bytes: if wired && pid == 0x4031 { 64 } else { 65 },
        output_bytes: if wired && pid == 0x4031 { 64 } else { 65 },
        feature_bytes: 0,
        node: 0,
    }
}
fn reason(report: &Value, interface: usize, assessment: usize) -> &str {
    report["interfaces"][interface]["assessments"][assessment]["reason"]
        .as_str()
        .unwrap()
}

#[test]
fn policy_precedence_matches_per_device_production_rules() {
    for (pid, wired, reader, profile) in [
        (0x4031, true, Reader::MchoseUsbHid, Profile::MchoseA7),
        (
            0x418c,
            true,
            Reader::MchoseUsbHid,
            Profile::MchoseYjxExperimental,
        ),
        (
            0x4245,
            false,
            Reader::MchoseHid,
            Profile::MchoseYjxExperimental,
        ),
    ] {
        let d = mouse(pid, wired);
        let mut p = ProviderPreferences::default();
        for step in 0..4 {
            match step {
                1 => {
                    if profile.experimental() {
                        p.enabled_experimental.insert(profile);
                    }
                }
                2 => {
                    p.disabled_profiles.insert(profile);
                }
                3 => {
                    p.disabled_readers.insert(reader);
                }
                _ => {}
            }
            let report = inventory_with(std::slice::from_ref(&d), reply(p.clone()), |_| Ok(None));
            let result = &report["interfaces"][0]["assessments"][0];
            assert_eq!(result["configured_enabled"], p.mouse_device_enabled(&d));
            assert_eq!(result["reader"], reader.id());
            assert_eq!(
                reason(&report, 0, 0),
                if step == 3 {
                    "reader_disabled"
                } else if step == 2 {
                    "profile_disabled"
                } else if profile.experimental() && step == 0 {
                    "experimental_opt_in_required"
                } else {
                    "eligible_for_reader"
                }
            );
        }
    }
}

#[test]
fn sinowealth_requires_base_keyboard_profile_as_well_as_opt_in() {
    let mut d = mouse(0x2004, false);
    d.vendor_id = 0x41e4;
    d.usage_page = 0xff02;
    d.usage = 2;
    d.input_bytes = 20;
    d.output_bytes = 20;
    let mut p = ProviderPreferences::default();
    p.enabled_experimental
        .insert(Profile::MchoseSinowealthExperimental);
    p.disabled_profiles.insert(Profile::MchoseKeyboard);
    assert!(!p.keyboard_device_enabled(&d));
    let report = inventory_with(&[d], reply(p), |_| Ok(None));
    assert_eq!(reason(&report, 0, 0), "profile_disabled");
}

#[test]
fn missing_or_invalid_host_policy_is_unknown_not_defaults() {
    for host_reply in [
        (json!({"ok":false,"error":{"code":"not_running"}}), 4),
        (
            json!({"ok":true,"data":{"preferences":{"unexpected":true}}}),
            0,
        ),
        (
            json!({"ok":true,"data":{"preferences":{"enabled_experimental":["mchose_a7"]}}}),
            0,
        ),
    ] {
        let report = inventory_with(&[mouse(0x4031, true)], host_reply, |_| Ok(Some(true)));
        assert_eq!(report["policy"]["source"], "unavailable");
        assert!(report["policy"]["configuration_generation"].is_null());
        for a in report["interfaces"][0]["assessments"].as_array().unwrap() {
            assert_eq!(a["reason"], "policy_unavailable");
            assert!(a["configured_enabled"].is_null());
        }
    }
}

#[test]
fn standard_descriptor_failures_are_separate_from_missing_fields_and_policy() {
    for (probe, expected) in [
        (Ok(None), "no_qualified_battery_field"),
        (Ok(Some(false)), "input_only_or_ambiguous_fields"),
        (Ok(Some(true)), "experimental_opt_in_required"),
        (
            Err(ReadError::new(Failure::AccessDenied, "private-device-path")),
            "access_denied",
        ),
        (
            Err(ReadError::new(Failure::Busy, "private-device-path")),
            "busy",
        ),
        (
            Err(ReadError::new(Failure::Disconnected, "private-device-path")),
            "disconnected",
        ),
        (
            Err(ReadError::new(Failure::Unsupported, "private-device-path")),
            "descriptor_unavailable",
        ),
    ] {
        let report = inventory_with(
            &[mouse(0xffff, false)],
            reply(ProviderPreferences::default()),
            |_| probe.clone(),
        );
        assert_eq!(reason(&report, 0, 0), expected);
        assert_eq!(report["interfaces"][0]["qualification"], "unclassified");
        assert!(!report.to_string().contains("private-"));
    }
}

#[test]
fn steelseries_ambiguity_cannot_be_reported_as_eligible() {
    let a = steelseries::tests::interface("secret", 0x1890);
    let mut b = a.clone();
    b.path = "another&mi_03\0".encode_utf16().collect();
    let mut p = ProviderPreferences::default();
    p.enabled_experimental
        .insert(Profile::SteelseriesDirectExperimental);
    let single = inventory_with(std::slice::from_ref(&a), reply(p.clone()), |_| Ok(None));
    assert_eq!(reason(&single, 0, 0), "eligible_for_reader");
    let ambiguous = inventory_with(&[a, b], reply(p), |_| Ok(None));
    for i in 0..2 {
        assert_eq!(reason(&ambiguous, i, 0), "ambiguous_collections");
        assert_eq!(
            ambiguous["interfaces"][i]["protocol_fingerprint"],
            json!({"row_id":"steelseries_aerox_1890","reason":"matched"})
        );
    }
}

#[test]
fn hidpp_receiver_pause_and_ambiguous_routes_use_real_grouping() {
    let mut d = mouse(0xc52b, false);
    d.vendor_id = 0x046d;
    d.usage_page = 0xff00;
    d.usage = 1;
    d.input_bytes = 7;
    d.output_bytes = 7;
    let mut p = ProviderPreferences::default();
    p.enabled_experimental
        .insert(Profile::LogitechHidppExperimental);
    let report = inventory_with(std::slice::from_ref(&d), reply(p.clone()), |_| Ok(None));
    assert_eq!(reason(&report, 0, 0), "receiver_identity_unverified");
    assert!(
        report["interfaces"][0]
            .get("protocol_fingerprint")
            .is_none()
    );
    let long = Device {
        path: "separate-long\0".encode_utf16().collect(),
        usage: 2,
        input_bytes: 20,
        output_bytes: 20,
        ..d.clone()
    };
    let report = inventory_with(&[d.clone(), long], reply(p.clone()), |_| Ok(None));
    for item in report["interfaces"].as_array().unwrap() {
        assert_eq!(
            item["assessments"][0]["reason"],
            "receiver_identity_unverified"
        );
        assert_eq!(
            item["assessments"][0]["receiver_inventory_candidate"],
            "unifying_c52b"
        );
    }
    let mut duplicate = d.clone();
    duplicate.path = "another\0".encode_utf16().collect();
    let report = inventory_with(&[d, duplicate], reply(p), |_| Ok(None));
    assert_eq!(reason(&report, 0, 0), "ambiguous_collections");
}

#[test]
fn inventory_redacts_identifiers_without_claiming_reads() {
    let report = inventory_with(
        &[mouse(0x4031, true)],
        reply(ProviderPreferences::default()),
        |_| Ok(None),
    );
    assert!(!report.to_string().contains("private-"));
    assert_eq!(report["inventory_schema_version"], 2);
    assert_eq!(report["battery_protocol_queried"], false);
    assert_eq!(report["policy"]["configuration_generation"], 7);
    assert_eq!(report["interfaces"][0]["compiled_profile"], "mchose_mouse");
    assert_eq!(
        report["interfaces"][0]["protocol_fingerprint"],
        json!({"row_id":"mchose_a7_4031","reason":"matched"})
    );
    assert_eq!(
        report["interfaces"][0]["qualification"],
        "known_protocol_fingerprint"
    );
    assert_eq!(
        report["interfaces"][0]["assessments"][0]["hardware_verification"],
        "not_checked"
    );
}

#[test]
fn inventory_explains_fingerprint_rejections_without_changing_qualification() {
    let a7 = mouse(0x4031, true);
    let g75 = Device {
        product_id: 0x3016,
        usage_page: 0xff00,
        input_bytes: 8,
        output_bytes: 0,
        feature_bytes: 519,
        ..a7.clone()
    };
    let steelseries = Device {
        path: "private-device-path&mi_02\0".encode_utf16().collect(),
        ..steelseries::tests::interface("private-container", 0x1890)
    };
    let a7_row = Some("mchose_a7_4031");
    for (device, row_id, mismatch) in [
        (
            Device {
                product_id: 0xffff,
                ..a7.clone()
            },
            None,
            "pid_mismatch",
        ),
        (
            Device {
                usage_page: 1,
                ..a7.clone()
            },
            a7_row,
            "usage_page_mismatch",
        ),
        (
            Device {
                usage: 2,
                ..a7.clone()
            },
            a7_row,
            "usage_mismatch",
        ),
        (
            Device {
                input_bytes: 65,
                ..a7.clone()
            },
            a7_row,
            "input_length_mismatch",
        ),
        (
            Device {
                output_bytes: 65,
                ..a7
            },
            a7_row,
            "output_length_mismatch",
        ),
        (g75, Some("mchose_g75_usb_3016"), "feature_length_mismatch"),
        (
            steelseries,
            Some("steelseries_aerox_1890"),
            "interface_mismatch",
        ),
    ] {
        let report = inventory_with(&[device], reply(ProviderPreferences::default()), |_| {
            Ok(Some(true))
        });
        let interface = &report["interfaces"][0];
        assert_eq!(interface["protocol_fingerprint"]["row_id"].as_str(), row_id);
        assert_eq!(interface["protocol_fingerprint"]["reason"], mismatch);
        assert!(interface["compiled_profile"].is_null());
        assert_eq!(interface["qualification"], "unclassified");
        assert_eq!(interface["assessments"][0]["reader"], "hid_standard");
        assert!(!report.to_string().contains("private-"));
    }
}

#[test]
fn disabling_primary_keeps_standard_descriptor_and_policy_independent() {
    let device = steelseries::tests::interface("separate-sources", 0x1890);
    let mut policy = ProviderPreferences::default();
    policy.enabled_experimental.extend([
        Profile::SteelseriesDirectExperimental,
        Profile::HidStandardExperimental,
    ]);
    for primary_disabled in [true, false] {
        if primary_disabled {
            policy.disabled_readers.insert(Reader::SteelseriesHid);
        } else {
            policy.disabled_readers.remove(&Reader::SteelseriesHid);
            policy
                .disabled_profiles
                .insert(Profile::SteelseriesDirectExperimental);
        }
        let report = inventory_with(std::slice::from_ref(&device), reply(policy.clone()), |_| {
            Ok(Some(true))
        });
        assert_eq!(
            reason(&report, 0, 0),
            if primary_disabled {
                "reader_disabled"
            } else {
                "profile_disabled"
            }
        );
        assert_eq!(reason(&report, 0, 1), "eligible_for_reader");
        assert_eq!(
            report["interfaces"][0]["assessments"][1]["configured_enabled"],
            true
        );
    }
}

#[test]
fn a_descriptor_hint_grants_no_reader_qualification() {
    let exact = vendor_status::tests::endpoint(vendor_status::Protocol::RapooVt9Pro1k, "exact");
    // Give the unsupported Dovetek Sparrow 98 receiver a synthetic similar descriptor.
    let similar = Device {
        vendor_id: 0x258a,
        product_id: 0x0150,
        ..exact.clone()
    };
    let missing_container = Device {
        container: None,
        ..exact.clone()
    };
    let report = inventory_with(
        &[exact, similar, missing_container],
        reply(ProviderPreferences::default()),
        |_| Ok(None),
    );
    assert_eq!(report["battery_protocol_queried"], false);
    assert_eq!(reason(&report, 0, 0), "experimental_opt_in_required");
    let hint = &report["interfaces"][1];
    assert_eq!(hint["protocol_candidates"]["basis"], "descriptor_shape");
    assert_eq!(
        hint["protocol_candidates"]["rows"],
        json!(["rapoo_vt9_pro_1k_185a"])
    );
    assert_eq!(hint["qualification"], "unclassified");
    assert!(hint["compiled_profile"].is_null());
    assert_eq!(hint["assessments"][0]["reader"], "hid_standard");
    assert_eq!(reason(&report, 2, 0), "receiver_container_unverified");
}

#[test]
fn documented_wired_endpoints_report_the_missing_transport_proof() {
    let metadata = [
        Device {
            product_id: 0x4400,
            usage: 0x000e,
            input_bytes: 32,
            output_bytes: 32,
            ..vendor_status::tests::endpoint(vendor_status::Protocol::RapooVt9Pro1k, "wired")
        },
        Device {
            product_id: 0x026e,
            ..vendor_status::tests::endpoint(vendor_status::Protocol::X23ProReceiver, "wired")
        },
    ];
    let report = inventory_with(&metadata, reply(ProviderPreferences::default()), |_| {
        Ok(None)
    });
    for (index, row) in ["rapoo_vt9_air_usb_4400", "eweadn_x23_pro_usb_026e"]
        .into_iter()
        .enumerate()
    {
        let item = &report["interfaces"][index];
        assert_eq!(
            item["protocol_candidates"],
            json!({
                "basis":"known_device","reason":"transport_unverified","rows":[row]
            })
        );
        assert_eq!(item["qualification"], "unclassified");
        assert_eq!(item["assessments"][0]["reader"], "hid_standard");
    }
}
