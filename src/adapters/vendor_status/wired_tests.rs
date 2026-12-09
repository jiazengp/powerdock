//! Explicit hardware acceptance of the two documented USB paths.
use super::{
    acceptance::{Apartment, X23_FEATURE_BYTES, X23_FEATURE_ID, open_verified},
    device, unverified_transport,
};
use std::{
    process::{Child, Command, ExitStatus},
    ptr::null_mut,
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Devices::HumanInterfaceDevice::*,
    Foundation::{GENERIC_READ, GENERIC_WRITE},
    Storage::FileSystem::WriteFile,
};

const RAPOO_ID: u8 = 0xba;
const CHILD_MODE: &str = "POWERDOCK_VT9_AIR_ACCEPTANCE_CHILD";
const TRIAL: &str = "POWERDOCK_VT9_AIR_TRIAL";

#[derive(Debug, PartialEq, Eq)]
struct RapooStatus {
    status: u8,
    raw_level: u8,
}

fn rapoo_request() -> [u8; 33] {
    let mut request = [0; 33];
    request[..3].copy_from_slice(&[RAPOO_ID, 0xff, 0xaa]);
    request
}

// Octans #7 captured the 32-byte 01 02 7F reply. Keep 0x7f as evidence.
fn rapoo_status(bytes: &[u8]) -> Option<RapooStatus> {
    if !matches!(bytes.len(), 32 | 33) {
        return None;
    }
    let payload = match bytes {
        [RAPOO_ID, payload @ ..] => payload,
        payload => payload,
    };
    let [1, status @ (1 | 2), raw_level, ..] = payload else {
        return None;
    };
    Some(RapooStatus {
        status: *status,
        raw_level: *raw_level,
    })
}

fn read_rapoo_status(handle: &device::Handle, bytes: usize) -> Result<Option<RapooStatus>, String> {
    let mut response = [0; 33];
    response[0] = RAPOO_ID;
    // SAFETY: handle is a live test HID handle and response is a 33-byte writable buffer.
    if !unsafe { HidD_GetInputReport(handle.0, response.as_mut_ptr().cast(), bytes as u32) } {
        return Err(format!(
            "VT9 Air GetInputReport failed: {}",
            std::io::Error::last_os_error()
        ));
    }
    Ok(rapoo_status(&response[..bytes]))
}

#[test]
fn wired_rapoo_fixture_keeps_the_high_raw_level_uninterpreted() {
    let mut payload = [0; 32];
    payload[..3].copy_from_slice(&[1, 2, 0x7f]);
    assert_eq!(
        rapoo_status(&payload),
        Some(RapooStatus {
            status: 2,
            raw_level: 0x7f,
        })
    );
    let mut prefixed = [RAPOO_ID; 33];
    prefixed[1..].copy_from_slice(&payload);
    assert_eq!(rapoo_status(&prefixed), rapoo_status(&payload));
    assert!(rapoo_status(&payload[..3]).is_none());
    prefixed[2] = 3;
    assert!(rapoo_status(&prefixed).is_none());
    assert_eq!(&rapoo_request()[..4], &[0xba, 0xff, 0xaa, 0]);
}

fn wait_for_child(child: &mut Child, deadline: Instant) -> std::io::Result<Option<ExitStatus>> {
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(Some(status));
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Ok(None);
        }
        thread::sleep(remaining.min(Duration::from_millis(10)));
    }
}

#[test]
#[ignore = "Hardware acceptance: plug in the exact Rapoo VT9 Air USB mouse"]
fn hardware_rapoo_vt9_air_control_report() -> Result<(), String> {
    let (_, test_module) = module_path!()
        .split_once("::")
        .ok_or("Missing test module path")?;
    let child_test = format!("{test_module}::wired_rapoo_child");
    let mut child = Command::new(std::env::current_exe().map_err(|e| e.to_string())?)
        .args(["--ignored", "--exact", "--nocapture", &child_test])
        .env(CHILD_MODE, "1")
        .spawn()
        .map_err(|error| error.to_string())?;
    // HidD control calls are synchronous. Retire the isolated driver handle if they stall.
    let deadline = Instant::now() + Duration::from_secs(4);
    let completed = wait_for_child(&mut child, deadline)
        .inspect_err(|_| {
            let _ = child.kill();
        })
        .map_err(|error| error.to_string())?;
    if let Some(status) = completed {
        return if status.success() {
            Ok(())
        } else {
            Err(format!("Wired acquisition fixture exited with {status}"))
        };
    }
    let cancel_error = child.kill().err();
    match wait_for_child(&mut child, Instant::now() + Duration::from_millis(250)) {
        Ok(Some(_)) => {
            Err("Wired acquisition exceeded four seconds and the test process stopped".into())
        }
        Ok(None) => Err(match cancel_error {
            Some(error) => {
                format!("Timed-out acquisition process could not be terminated: {error}")
            }
            None => "Wired acquisition timed out and Windows has not confirmed process exit".into(),
        }),
        Err(error) => Err(format!(
            "Could not verify timed-out acquisition process exit: {error}"
        )),
    }
}

#[test]
#[ignore = "Child entry point; run through hardware_rapoo_vt9_air_control_report"]
fn wired_rapoo_child() -> Result<(), String> {
    if std::env::var(CHILD_MODE).as_deref() != Ok("1") {
        return Err("Run the parent acquisition fixture".into());
    }
    let trial = std::env::var(TRIAL).unwrap_or_else(|_| "write32".into());
    let (set_output_report, output_bytes): (bool, usize) = match trial.as_str() {
        "write32" => (false, 32),
        "write33" => (false, 33),
        "set32" => (true, 32),
        "set33" => (true, 33),
        _ => return Err(format!("{TRIAL} must be write32, write33, set32, or set33")),
    };
    let interfaces = device::enumerate()?;
    let mut matches = interfaces.iter().filter(|interface| {
        unverified_transport(interface) == Some("rapoo_vt9_air_usb_4400")
            && (interface.input_bytes, interface.output_bytes) == (32, 32)
    });
    let endpoint = matches
        .next()
        .ok_or("Missing the exact 24AE:4400 FF00:000E 32/32 collection")?;
    if matches.next().is_some() {
        return Err("Use one unambiguous VT9 Air USB mouse".into());
    }
    let (handle, descriptor) = open_verified(endpoint, GENERIC_READ | GENERIC_WRITE)?;
    if !descriptor.declares(HidP_Input, RAPOO_ID, 32)
        || !descriptor.declares(HidP_Output, RAPOO_ID, 32)
    {
        return Err("The VT9 Air collection does not declare both 0xBA directions".into());
    }
    let input_bytes = usize::from(endpoint.input_bytes);
    let before_write = read_rapoo_status(&handle, input_bytes);
    let mut written = 0;
    let mut command = rapoo_request();
    let sent = if set_output_report {
        // SAFETY: handle is live and command holds at least output_bytes initialized octets.
        unsafe { HidD_SetOutputReport(handle.0, command.as_mut_ptr().cast(), output_bytes as u32) }
    } else {
        // SAFETY: handle is live and command/written are live locals for the synchronous call.
        (unsafe {
            WriteFile(
                handle.0,
                command.as_ptr(),
                output_bytes as u32,
                &mut written,
                null_mut(),
            )
        }) != 0
    };
    if !sent {
        return Err(format!(
            "VT9 Air {trial} send failed: {}",
            std::io::Error::last_os_error()
        ));
    }
    if set_output_report {
        println!("trial={trial} output_buffer_bytes={output_bytes}");
    } else {
        if !(u32::from(endpoint.output_bytes)..=output_bytes as u32).contains(&written) {
            return Err(format!(
                "VT9 Air {trial} transferred {written} of {output_bytes} bytes"
            ));
        }
        println!("trial={trial} output_buffer_bytes={output_bytes} bytes_written={written}");
    }
    for _ in 0..4 {
        thread::sleep(Duration::from_millis(50));
        if let Some(reading) = read_rapoo_status(&handle, input_bytes)? {
            let baseline = match &before_write {
                Ok(Some(before)) if *before == reading => "unchanged_from_before",
                Ok(Some(_)) => "different_from_before",
                Ok(None) => "no_recognized_report_before",
                Err(_) => "baseline_read_failed",
            };
            println!(
                "trial={trial} requested_input_report=ba input_buffer_bytes={input_bytes} baseline_comparison={baseline} status_byte={} raw_level={} before_write={before_write:?}",
                reading.status, reading.raw_level,
            );
            return Ok(());
        }
    }
    Err("The VT9 Air did not return a recognized 0xBA response shape".into())
}

#[test]
#[ignore = "Hardware acceptance: plug in the exact EWEADN X23 Pro USB mouse"]
fn hardware_x23_pro_usb_report_declarations() -> Result<(), String> {
    let interfaces = device::enumerate()?;
    let mut found = false;
    for item in interfaces
        .iter()
        .filter(|item| unverified_transport(item) == Some("eweadn_x23_pro_usb_026e"))
    {
        let (_handle, descriptor) = open_verified(item, 0)?;
        let input = descriptor.declares(HidP_Input, 0x04, item.input_bytes);
        let feature = descriptor.declares(HidP_Feature, X23_FEATURE_ID, item.feature_bytes);
        println!(
            "vid=04f3 pid=026e usage_page=000a usage=0000 input_bytes={} output_bytes={} feature_bytes={} declares_input_04={input} declares_feature_05={feature}",
            item.input_bytes, item.output_bytes, item.feature_bytes
        );
        found = true;
    }
    if !found {
        return Err("Missing the exact 04F3:026E 000A:0000 collection".into());
    }
    Ok(())
}

#[test]
#[ignore = "Hardware acceptance: requires one X23 Pro USB with its documented 0x04 input report"]
fn hardware_x23_pro_usb_first_report() -> Result<(), String> {
    use std::sync::{Arc, atomic::AtomicU64, mpsc};

    let feature = std::env::var("POWERDOCK_X23_USB_FEATURE").as_deref() == Ok("1");
    let interfaces = device::enumerate()?;
    let mut matches = interfaces.iter().filter(|item| {
        unverified_transport(item) == Some("eweadn_x23_pro_usb_026e") && item.input_bytes == 32
    });
    let endpoint = matches
        .next()
        .ok_or("No exact X23 Pro USB status collection with a 32-byte input")?;
    if matches.next().is_some() {
        return Err("More than one X23 Pro USB status collection matches".into());
    }
    let (_handle, descriptor) = open_verified(endpoint, 0)?;
    if !descriptor.declares(HidP_Input, 0x04, 32) {
        return Err("The X23 Pro USB descriptor does not declare input 0x04".into());
    }
    if feature
        && (endpoint.feature_bytes != X23_FEATURE_BYTES
            || !descriptor.declares(HidP_Feature, X23_FEATURE_ID, X23_FEATURE_BYTES))
    {
        return Err(
            "Feature acceptance requires ID 0x05 and a 136-byte Feature buffer on the same collection".into(),
        );
    }
    let _apartment = Apartment::initialize()?;
    let (wake, events) = mpsc::sync_channel(1);
    let generation = AtomicU64::new(1);
    let started = Instant::now();
    let session = super::Session::open_x23_usb_for_acceptance(
        endpoint,
        &generation,
        started,
        Arc::new(move || {
            let _ = wake.try_send(());
        }),
    )
    .map_err(|error| error.to_string())?;
    let wait_from = if feature {
        session
            .get_x23_usb_feature_for_acceptance(&generation)
            .map_err(|error| error.to_string())?
    } else {
        started
    };
    let report = session
        .wait_for_first_report(&events, wait_from, Duration::from_secs(6))
        .map_err(|error| error.to_string())?;
    let level = report
        .reading
        .percent()
        .ok_or("No reported battery percentage")?;
    println!(
        "x23_usb_percent={level} feature_requested={feature} report_ms={}",
        report.observed.1.duration_since(wait_from).as_millis()
    );
    Ok(())
}
