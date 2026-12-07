//! Compare the X23 Pro heartbeat with one read-only Feature request on its sibling collection.
use super::{
    Endpoint, Protocol, Session,
    acceptance::{Apartment, X23_FEATURE_BYTES, X23_FEATURE_ID, open_verified, read_x23_feature},
    device, enumerate_from, receiver_container,
    subscription::Observation,
};
use crate::battery::Failure;
use device::feature::OpenDevice;
use std::{
    sync::{Arc, atomic::AtomicU64, mpsc},
    time::{Duration, Instant},
};
use windows::Storage::FileAccessMode;
use windows_sys::Win32::Devices::HumanInterfaceDevice::{HidP_Feature, HidP_Input};

const OBSERVATION_WINDOW: Duration = Duration::from_millis(800);
const PASSIVE_WINDOW: Duration = Duration::from_secs(6);

#[derive(PartialEq, Eq)]
struct RfPair {
    status: Endpoint,
    feature: device::Device,
}

fn observe_passively(
    session: &Session,
    events: &mpsc::Receiver<()>,
    interval: Duration,
) -> Result<Option<Observation>, String> {
    let started = session
        .arm_first_report()
        .map_err(|error| error.to_string())?;
    match session.wait_for_first_report(events, started, interval) {
        Ok(report) => Ok(Some(report)),
        Err(error) if error.code() == Failure::Timeout => Ok(None),
        Err(error) => Err(format!("Passive baseline: {error}")),
    }
}

impl RfPair {
    fn select(interfaces: &[device::Device]) -> Result<Self, String> {
        let mut candidates = enumerate_from(interfaces)
            .into_iter()
            .filter(|endpoint| endpoint.protocol == Protocol::X23ProReceiver);
        let status = candidates
            .next()
            .ok_or("Missing an unambiguous X23 Pro 04F3:026F status collection")?;
        if candidates.next().is_some() {
            return Err("Use one X23 Pro 04F3:026F receiver for this test".into());
        }
        let container = receiver_container(&status.metadata)
            .ok_or("The X23 Pro status collection has no trusted receiver container")?;
        let status_path = device::interface_path(&status.metadata.path);
        let mut features = interfaces.iter().filter(|feature| {
            (feature.vendor_id, feature.product_id, feature.usage_page)
                == (
                    status.metadata.vendor_id,
                    status.metadata.product_id,
                    0x000a,
                )
                && (
                    feature.input_bytes,
                    feature.output_bytes,
                    feature.feature_bytes,
                ) == (0, 0, X23_FEATURE_BYTES)
                && receiver_container(feature).is_some_and(|id| id.eq_ignore_ascii_case(container))
                && !device::interface_path(&feature.path).eq_ignore_ascii_case(&status_path)
        });
        let feature = features
            .next()
            .ok_or("Missing the same receiver's 136-byte Feature-only collection")?;
        if features.next().is_some() {
            return Err("More than one X23 Pro Feature collection matches".into());
        }
        Ok(Self {
            status,
            feature: feature.clone(),
        })
    }

    fn verify_present(&self) -> Result<(), String> {
        if matches!(Self::select(&device::enumerate()?), Ok(current) if &current == self) {
            Ok(())
        } else {
            Err("The receiver's status or Feature collection changed during the trial".into())
        }
    }
}

#[test]
#[ignore = "Hardware acceptance: uses an exact X23 Pro 04F3:026F receiver and its Feature collection"]
fn hardware_x23_pro_rf_feature_trigger() -> Result<(), String> {
    let pair = RfPair::select(&device::enumerate()?)?;
    let (_status_handle, status_descriptor) = open_verified(&pair.status.metadata, 0)?;
    let (_feature_handle, feature_descriptor) = open_verified(&pair.feature, 0)?;
    if !status_descriptor.declares(HidP_Input, 0x04, 32)
        || !feature_descriptor.declares(HidP_Feature, X23_FEATURE_ID, X23_FEATURE_BYTES)
    {
        return Err("The exact Input 0x04 and Feature 0x05 declarations are required".into());
    }

    let _apartment = Apartment::initialize()?;
    let (wake, events) = mpsc::sync_channel(1);
    let generation = AtomicU64::new(1);
    let started = Instant::now();
    let session = Session::open_rf_for_acceptance(
        &pair.status,
        &generation,
        started,
        Arc::new(move || {
            let _ = wake.try_send(());
        }),
    )
    .map_err(|error| error.to_string())?;
    let feature = OpenDevice::open(
        &pair.feature.path,
        FileAccessMode::Read,
        Instant::now() + Duration::from_secs(2),
        &generation,
        1,
    )
    .map_err(|error| error.to_string())?;
    if feature.0.VendorId().ok() != Some(pair.feature.vendor_id)
        || feature.0.ProductId().ok() != Some(pair.feature.product_id)
        || feature.0.UsagePage().ok() != Some(pair.feature.usage_page)
        || feature.0.UsageId().ok() != Some(pair.feature.usage)
    {
        return Err("The opened X23 Pro Feature collection identity changed".into());
    }

    let first_passive = observe_passively(&session, &events, PASSIVE_WINDOW)?;
    let next_passive = if first_passive.is_some() {
        observe_passively(&session, &events, PASSIVE_WINDOW)?
    } else {
        None
    };
    let passive_spacing = first_passive
        .as_ref()
        .zip(next_passive.as_ref())
        .map(|(first, next)| next.observed.1.duration_since(first.observed.1));
    if next_passive.is_some() {
        session
            .arm_first_report()
            .map_err(|error| error.to_string())?;
    }

    pair.verify_present()?;
    if session
        .first_report_for_acceptance()
        .map_err(|error| error.to_string())?
        .is_some()
    {
        return Err(
            "A passive status packet arrived while preparing the Feature request. Retry the trial"
                .into(),
        );
    }
    let deadline = Instant::now() + OBSERVATION_WINDOW;
    if let Some((next, spacing)) = next_passive.as_ref().zip(passive_spacing)
        && deadline >= next.observed.1 + spacing
    {
        return Err(
            "The request window overlaps the expected passive heartbeat. Retry the trial".into(),
        );
    }
    // Keep the existing latch, so a report from before or during submission
    // makes the trial inconclusive instead of counting as a response.
    let submitted = read_x23_feature(&feature, deadline, &generation)
        .map_err(|error| format!("Read-only Feature request: {error}"))?;
    let follow_up = session
        .wait_for_first_report(
            &events,
            submitted,
            deadline.saturating_duration_since(submitted),
        )
        .map_err(|error| format!("Status after Feature request: {error}"))?;
    pair.verify_present()?;
    let follow_up_level = follow_up
        .reading
        .percent()
        .ok_or("No battery percentage after Feature request")?;
    println!(
        "passive_reports={} passive_interval_ms={} feature_reply_bytes={X23_FEATURE_BYTES} post_request_percent={follow_up_level} post_request_report_ms={}",
        usize::from(first_passive.is_some()) + usize::from(next_passive.is_some()),
        passive_spacing.map_or_else(
            || "unobserved".into(),
            |spacing| spacing.as_millis().to_string()
        ),
        follow_up.observed.1.duration_since(submitted).as_millis(),
    );
    Ok(())
}

#[test]
fn x23_rf_pair_requires_one_distinct_feature_collection_on_the_same_receiver() {
    let status = super::tests::endpoint(Protocol::X23ProReceiver, "status");
    let mut feature = super::tests::endpoint(Protocol::X23ProReceiver, "feature");
    feature.container.clone_from(&status.container);
    feature.input_bytes = 0;
    feature.feature_bytes = X23_FEATURE_BYTES;
    let pair = RfPair::select(&[status.clone(), feature.clone()]).unwrap();
    assert_eq!(pair.status.metadata, status);
    assert_eq!(pair.feature, feature);

    for invalid in [
        device::Device {
            path: status.path.clone(),
            ..feature.clone()
        },
        device::Device {
            container: Some("another-device".into()),
            ..feature.clone()
        },
        device::Device {
            container: None,
            ..feature.clone()
        },
        device::Device {
            product_id: 0x026e,
            ..feature.clone()
        },
        device::Device {
            usage_page: 1,
            ..feature.clone()
        },
        device::Device {
            feature_bytes: 135,
            ..feature.clone()
        },
        device::Device {
            output_bytes: 1,
            ..feature.clone()
        },
        device::Device {
            input_bytes: 1,
            ..feature.clone()
        },
    ] {
        assert!(RfPair::select(&[status.clone(), invalid]).is_err());
    }
    assert!(RfPair::select(&[status.clone(), feature.clone(), feature]).is_err());
    assert!(RfPair::select(&[status]).is_err());
}

#[test]
fn x23_rf_passive_timeout_is_a_quiet_baseline_but_listener_failure_is_an_error() {
    let mut bytes = [0; 32];
    bytes[..5].copy_from_slice(&[0x04, 1, 2, 2, 50]);
    let session = Session::with_test_report(Protocol::X23ProReceiver, &bytes);
    let (wake, events) = mpsc::channel();
    assert!(
        observe_passively(&session, &events, Duration::ZERO)
            .unwrap()
            .is_none()
    );
    drop(wake);
    assert!(observe_passively(&session, &events, Duration::from_secs(1)).is_err());
}
