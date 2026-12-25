//! Read-only HID eligibility, using the production fingerprints and descriptors.
use crate::{
    adapters::{
        SourcePolicy,
        device::{self, Device},
        hid_standard, hidpp, local_hid, mchose, steelseries, vendor_status,
    },
    battery::{Failure, ReadError},
    settings::{Profile, ProviderPreferences, Reader},
};
use serde_json::{Value, json};

#[cfg(test)]
mod tests;

pub(super) fn inventory(devices: &[Device], policy_reply: (Value, i32)) -> Value {
    inventory_with(devices, policy_reply, |d| {
        hid_standard::inspect(d).map(|d| d.map(|d| d.feature_readable()))
    })
}

fn assessment(
    reader: Reader,
    profiles: &[Profile],
    policy: Option<&ProviderPreferences>,
    qualification: Option<&str>,
) -> Value {
    let enabled = policy.map(|p| p.reader(reader) && profiles.iter().all(|id| p.profile(*id)));
    let (stage, reason) = if let Some(reason) = qualification {
        ("qualification", reason)
    } else if let Some(p) = policy {
        if !p.reader(reader) {
            ("policy", "reader_disabled")
        } else if profiles.iter().any(|id| p.disabled_profiles.contains(id)) {
            ("policy", "profile_disabled")
        } else if enabled == Some(false) {
            ("policy", "experimental_opt_in_required")
        } else {
            ("qualification", "eligible_for_reader")
        }
    } else {
        ("policy", "policy_unavailable")
    };
    json!({"reader":reader.id(),"profiles":profiles,"stage":stage,"reason":reason,
        "configured_enabled":enabled,"hardware_verification":"not_checked"})
}

fn inventory_with(
    devices: &[Device],
    (reply, code): (Value, i32),
    mut descriptor: impl FnMut(&Device) -> Result<Option<bool>, ReadError>,
) -> Value {
    // Never load/migrate settings here. Only a same-executable host can provide
    // the effective policy; an absent/stale host must not become default policy.
    let policy = (code == 0 && reply["ok"] == true)
        .then(|| {
            serde_json::from_value::<ProviderPreferences>(reply["data"]["preferences"].clone()).ok()
        })
        .flatten()
        .filter(ProviderPreferences::valid);
    let policy_status = if policy.is_some() {
        "running_host_snapshot"
    } else {
        "unavailable"
    };
    let policy_error = if policy.is_some() {
        Value::Null
    } else {
        json!(match reply["error"]["code"].as_str() {
            Some("not_running") => "not_running",
            Some("executable_mismatch") => "executable_mismatch",
            Some("transport_failure") => "transport_failure",
            _ => "invalid_policy_snapshot",
        })
    };
    let hidpp = hidpp::enumerate_from(devices);
    let steelseries = steelseries::enumerate_from(devices);
    let vendor_status = vendor_status::enumerate_from(devices);
    let interfaces: Vec<_> = devices
        .iter()
        .map(|d| {
            interface(
                d,
                policy.as_ref(),
                &hidpp,
                &steelseries,
                &vendor_status,
                descriptor(d),
            )
        })
        .collect();
    json!({"inventory_schema_version":2,"scope":"present_hid_interfaces","battery_protocol_queried":false,
        "standard_descriptors_inspected":true,"identifiers_redacted":true,"interfaces":interfaces,
        "policy":{"source":policy_status,"error_code":policy_error,"configuration_generation":if policy.is_some() {reply["data"]["configuration_generation"].clone()}else{Value::Null}},
        "note":"Reader eligibility is not a battery reading, connection proof, hardware verification or scheduling decision. Unclassified HID does not rule out Windows/Bluetooth support; interfaces unavailable to metadata enumeration are outside this inventory."})
}

fn interface(
    d: &Device,
    policy: Option<&ProviderPreferences>,
    hidpp: &hidpp::Inventory,
    steelseries: &[Device],
    vendor_status: &[vendor_status::Endpoint],
    descriptor: Result<Option<bool>, ReadError>,
) -> Value {
    let mut assessments = Vec::new();
    let mut compiled_profile = None;
    let assess = |adapter: SourcePolicy, qualification| {
        assessment(adapter.reader, adapter.affected_by, policy, qualification)
    };
    if let Some(adapter) = mchose::mouse_assessment(d) {
        compiled_profile = Some(adapter.compiled_profile);
        assessments.push(assess(adapter, None));
    }
    if let Some(adapter) = mchose::keyboard_assessment(d) {
        compiled_profile = Some(adapter.compiled_profile);
        assessments.push(assess(adapter, None));
    }
    if hidpp::eligible_collection(d) {
        let adapter = hidpp::SOURCE_POLICY;
        compiled_profile = Some(adapter.compiled_profile);
        let path = [device::interface_path(&d.path)];
        let receiver = hidpp.receivers.iter().find(|r| r.matches_interface(&path));
        let block = if receiver.is_some() {
            Some("receiver_identity_unverified")
        } else if !hidpp
            .direct
            .iter()
            .any(|candidate| candidate.matches_interface(&path))
        {
            Some("ambiguous_collections")
        } else {
            None
        };
        let mut entry = assess(adapter, block);
        if receiver.is_some_and(hidpp::Receiver::unifying_inventory_candidate) {
            entry["receiver_inventory_candidate"] = json!("unifying_c52b");
        }
        assessments.push(entry);
    }
    if steelseries::profile(d).is_some() {
        let adapter = steelseries::SOURCE_POLICY;
        compiled_profile = Some(adapter.compiled_profile);
        let block = (!steelseries.contains(d)).then_some("ambiguous_collections");
        assessments.push(assess(adapter, block));
    }
    if let Some(protocol) = vendor_status::protocol(d) {
        let adapter = vendor_status::assessment(protocol);
        compiled_profile = Some(adapter.compiled_profile);
        let block = if vendor_status::receiver_container(d).is_none() {
            Some("receiver_container_unverified")
        } else {
            (!vendor_status.iter().any(|endpoint| &endpoint.metadata == d))
                .then_some("ambiguous_collections")
        };
        assessments.push(assess(adapter, block));
    }
    let qualification = if compiled_profile.is_some() {
        "known_protocol_fingerprint"
    } else {
        "unclassified"
    };
    let standard = match descriptor {
        Ok(Some(readable)) => assessment(
            Reader::HidStandard,
            &[Profile::HidStandardExperimental],
            policy,
            (!readable).then_some("input_only_or_ambiguous_fields"),
        ),
        Ok(None) => {
            json!({"reader":"hid_standard","stage":"descriptor","reason":"no_qualified_battery_field","configured_enabled":null})
        }
        // Do not emit native error strings: future errors may contain paths.
        Err(error) => {
            json!({"reader":"hid_standard","stage":"descriptor","reason":match error.code() {
                Failure::AccessDenied=>"access_denied", Failure::Busy=>"busy", Failure::Disconnected=>"disconnected", _=>"descriptor_unavailable"
            },"configured_enabled":null})
        }
    };
    assessments.push(standard);
    let mut report = json!({"vid":d.vendor_id,"pid":d.product_id,"usage_page":d.usage_page,"usage":d.usage,
            "input_bytes":d.input_bytes,"output_bytes":d.output_bytes,"feature_bytes":d.feature_bytes,
            "compiled_profile":compiled_profile,
            "qualification":qualification,"assessments":assessments});
    report["interface_id"] = json!(local_hid::interface_id(d));
    report["local_templates"] = json!(local_hid::candidates(d));
    if let Some(profile) = policy.and_then(|p| {
        p.local_profiles
            .iter()
            .find(|profile| profile.interface_id == local_hid::interface_id(d))
    }) {
        report["local_profile"] = json!({"id":profile.id,"template":profile.template,
            "descriptor_matches":profile.matches(d),"enabled":profile.enabled,
            "reader_enabled":policy.is_some_and(|p| p.reader(Reader::LocalHid)),
            "compiled_profile_precedence":local_hid::compiled(d),"hardware_verification":"not_checked"});
    }
    if let Some(fingerprint) = crate::adapters::protocol_fingerprint(d) {
        report["protocol_fingerprint"] = json!(fingerprint);
    }
    if compiled_profile.is_none() {
        if let Some(candidate) = vendor_status::unverified_transport(d) {
            report["protocol_candidates"] =
                json!({"basis":"known_device","reason":"transport_unverified","rows":[candidate]});
        } else {
            let hints = vendor_status::similar_protocols(d);
            if !hints.is_empty() {
                report["protocol_candidates"] = json!({"basis":"descriptor_shape","rows":hints});
            }
        }
    }
    report
}
