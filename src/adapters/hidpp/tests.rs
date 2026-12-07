use super::*;

pub(super) mod unifying;

pub(super) fn interface(container: &str, pid: u16, usage: u16) -> device::Device {
    let bytes = if usage == 1 { 7 } else { 20 };
    device::Device {
        path: format!("synthetic-{container}-{usage}\0")
            .encode_utf16()
            .collect(),
        container: Some(container.into()),
        vendor_id: 0x046d,
        product_id: pid,
        product: "Synthetic HID++ peripheral".into(),
        usage_page: 0xff00,
        usage,
        input_bytes: bytes,
        output_bytes: bytes,
        feature_bytes: 0,
        node: 0,
    }
}
#[test]
fn collection_discovery_is_strict_and_two_report_routes_share_one_candidate() {
    let short = interface("direct", 0xb001, 1);
    let long = interface("direct", 0xb001, 2);
    let inventory = enumerate_from(&[short.clone(), long.clone()]);
    assert_eq!(inventory.direct.len(), 1);
    assert!(inventory.receivers.is_empty());
    let device = &inventory.direct[0];
    assert_eq!(device.id, route_id(&device.gate_key(), 0xff));
    assert_eq!(device.route.endpoints.len(), 2);
    assert!(device.matches_interface(&["SYNTHETIC-DIRECT-1".into()]));
    let mut invalid = short.clone();
    invalid.vendor_id = 0x1234;
    assert!(enumerate_from(&[invalid]).direct.is_empty());
    let mut invalid = short.clone();
    invalid.usage_page = 0xff43;
    assert!(enumerate_from(&[invalid]).direct.is_empty());
    let mut invalid = long;
    invalid.output_bytes = 64;
    assert!(enumerate_from(&[invalid]).direct.is_empty());
    assert!(enumerate_from(&[short.clone(), short]).direct.is_empty());
}
#[test]
fn receivers_have_grouped_metadata_without_placeholder_devices() {
    let inventory = enumerate_from(&[
        interface("receiver-one", 0xc52b, 1),
        interface("receiver-one", 0xc52b, 2),
        interface("receiver-two", 0xc52b, 1),
        interface("receiver-two", 0xc52b, 2),
    ]);
    assert!(inventory.direct.is_empty());
    let [first, second] = inventory.receivers.as_slice() else {
        panic!("Expected two receiver collections groups")
    };
    assert_ne!(first.route.key, second.route.key);
    assert!(first.unifying_inventory_candidate());
    assert!(second.unifying_inventory_candidate());
    assert_eq!(first.route.endpoints.len(), 2);
    assert_eq!(second.route.endpoints.len(), 2);
    assert_ne!(
        route_id(&first.route.key, 1),
        route_id(&second.route.key, 1)
    );
}

#[test]
fn only_the_exact_unifying_short_long_group_is_an_inventory_candidate() {
    for pid in [0xc52b, 0xc548, 0xb001] {
        let short = interface("receiver", pid, 1);
        let long = interface("receiver", pid, 2);
        assert!(
            !enumerate_from(std::slice::from_ref(&short))
                .receivers
                .iter()
                .any(Receiver::unifying_inventory_candidate)
        );
        let inventory = enumerate_from(&[short, long]);
        assert_eq!(
            inventory
                .receivers
                .iter()
                .any(Receiver::unifying_inventory_candidate),
            pid == 0xc52b
        );
        if pid == 0xc52b {
            assert!(inventory.direct.is_empty());
        }
    }
    let mut short = interface("receiver", 0xc52b, 1);
    let mut long = interface("receiver", 0xc52b, 2);
    for invalid in ["", "0000000000000000ffffffffffffffff"] {
        short.container = Some(invalid.into());
        long.container = Some(invalid.into());
        let inventory = enumerate_from(&[short.clone(), long.clone()]);
        assert!(!inventory.receivers[0].unifying_inventory_candidate());
    }
    short.container = Some("receiver".into());
    long.container = Some("Receiver".into());
    let inventory = enumerate_from(&[short, long]);
    assert!(!inventory.receivers[0].unifying_inventory_candidate());
}
