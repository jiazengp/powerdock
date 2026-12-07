use super::*;

pub(crate) fn endpoint(protocol: Protocol, suffix: &str) -> device::Device {
    let (vendor_id, product_id, usage_page, usage, input_bytes) = match protocol {
        Protocol::RapooVt9Pro1k => (0x24ae, 0x185a, 0xff00, 2, 7),
        Protocol::X23ProReceiver => (0x04f3, 0x026f, 0x000a, 0, 32),
    };
    device::Device {
        path: format!("synthetic&mi_01#{suffix}\0")
            .encode_utf16()
            .collect(),
        node: 0,
        container: Some(format!("synthetic-vendor-container-{suffix}")),
        vendor_id,
        product_id,
        product: "Untrusted display name".into(),
        usage_page,
        usage,
        input_bytes,
        output_bytes: 0,
        feature_bytes: 0,
    }
}

#[test]
fn accepts_only_the_documented_receivers_and_status_collections() {
    for variant in [Protocol::RapooVt9Pro1k, Protocol::X23ProReceiver] {
        let status = endpoint(variant, "status");
        assert_eq!(protocol(&status), Some(variant));
        let mut unrelated = status.clone();
        unrelated.product_id += 1;
        assert_eq!(protocol(&unrelated), None);
        unrelated = status.clone();
        unrelated.usage = 1;
        assert_eq!(protocol(&unrelated), None);
        unrelated = status.clone();
        unrelated.input_bytes += 1;
        assert_eq!(protocol(&unrelated), None);
        let mut duplicate = endpoint(variant, "extra-collection");
        duplicate.container = status.container.clone();
        assert!(enumerate_from(&[status.clone(), duplicate.clone()]).is_empty());
        let mut missing_container = status;
        missing_container.container = None;
        duplicate.container = Some("0000000000000000ffffffffffffffff".into());
        assert!(enumerate_from(&[missing_container, duplicate]).is_empty());
    }
    let mut sibling = endpoint(Protocol::X23ProReceiver, "feature");
    sibling.input_bytes = 0;
    sibling.feature_bytes = 136;
    let mut wired = endpoint(Protocol::X23ProReceiver, "wired");
    wired.product_id = 0x026e;
    let mut air = endpoint(Protocol::RapooVt9Pro1k, "air");
    air.product_id = 0x4400;
    assert!(enumerate_from(&[sibling, wired, air]).is_empty());
}

#[test]
fn rejects_bad_frames_and_never_infers_charge_from_a_percentage() {
    let rapoo = Protocol::RapooVt9Pro1k;
    let sample = [0xbb, 0xb0, 0x42, 0x40, 0x06, 0x01, 37];
    let reading = rapoo.decode(&sample).unwrap().unwrap();
    assert_eq!(reading.percent(), Some(37));
    assert_eq!(reading.power, Power::Unknown);
    assert!(rapoo.decode(&sample[..6]).is_err());
    assert!(
        rapoo
            .decode(&[0xbc, 0xb0, 0x42, 0x40, 0x06, 1, 37])
            .unwrap()
            .is_none()
    );
    assert!(
        rapoo
            .decode(&[0xbb, 0xbf, 0x42, 0x40, 0x06, 1, 37])
            .is_err()
    );
    assert!(
        rapoo
            .decode(&[0xbb, 0xb0, 0x42, 0x40, 0x06, 2, 37])
            .is_err()
    );
    for invalid in [0, 101, 255] {
        let mut frame = sample;
        frame[6] = invalid;
        assert_eq!(rapoo.decode(&frame).unwrap_err(), Failure::InvalidReply);
    }

    let x23 = Protocol::X23ProReceiver;
    let mut sample = [0; 32];
    sample[..10].copy_from_slice(&[4, 1, 2, 2, 60, 0, 0, 0, 1, 0x11]);
    assert_eq!(x23.decode(&sample).unwrap().unwrap().percent(), Some(60));
    sample[4] = 0;
    assert_eq!(x23.decode(&sample).unwrap().unwrap().percent(), Some(0));
    sample[4] = 101;
    assert!(x23.decode(&sample).is_err());
    sample[2] = 1;
    sample[4] = 100;
    sample[5] = 1;
    let reading = x23.decode(&sample).unwrap().unwrap();
    assert_eq!(reading.percent(), Some(100));
    assert_eq!(reading.power, Power::Unknown);
    assert!(x23.decode(&sample[..6]).is_err());
    sample[1] = 0;
    assert!(x23.decode(&sample).unwrap().is_none());
}

#[test]
#[ignore = "Hardware acceptance: requires an awake VT9 Pro 1K or X23 Pro 2.4 GHz receiver"]
fn hardware_passive_status_first_report() -> Result<(), String> {
    use super::acceptance::Apartment;
    use std::{
        sync::{Arc, atomic::AtomicU64, mpsc},
        time::Instant,
    };

    let endpoints = enumerate_from(&device::enumerate()?);
    if endpoints.is_empty() {
        return Err("Attach a supported 24AE:185A or 04F3:026F receiver".into());
    }
    let _apartment = Apartment::initialize()?;
    let generation = AtomicU64::new(1);
    for endpoint in endpoints {
        let (wake, events) = mpsc::sync_channel(1);
        let name = endpoint.protocol.name();
        let started = Instant::now();
        let session = Session::open_rf_for_acceptance(
            &endpoint,
            &generation,
            started,
            Arc::new(move || {
                let _ = wake.try_send(());
            }),
        )
        .map_err(|error| format!("{name}: {error}"))?;
        let observation = session
            .wait_for_first_report(&events, started, Duration::from_secs(7))
            .map_err(|error| format!("{name}: {error}"))?;
        let level = observation
            .reading
            .percent()
            .ok_or("No exact battery percentage")?;
        println!(
            "{name}: {level}%, first report {} ms",
            observation.observed.1.duration_since(started).as_millis()
        );
    }
    Ok(())
}
