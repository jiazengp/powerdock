//! Read-only battery query for the wired G75 V2 (3837:3016).
use crate::{
    adapters::device::{Device, feature},
    battery::{Failure, Kind, Power, ReadError, Reading, Value},
};
use std::{
    sync::atomic::AtomicU64,
    time::{Duration, Instant},
};
use windows::Storage::{FileAccessMode, Streams::DataWriter};

pub(super) const REPORT_BYTES: usize = 520;
const REPORT_ID: u16 = 0x06;
// Report ID, battery GET, layer, reserved, page count, page, little-endian length.
const BATTERY_HEADER: [u8; 8] = [0x06, 0x87, 0, 0, 1, 0, 2, 0];
const REPLY_BYTES: usize = BATTERY_HEADER.len() + 2;

fn parse(reply: &[u8]) -> Result<Reading, ReadError> {
    // WinRT returns the received bytes. The native HID API pads to the descriptor length.
    if !matches!(reply.len(), REPLY_BYTES | REPORT_BYTES) || !reply.starts_with(&BATTERY_HEADER) {
        return Err(ReadError::new(
            Failure::InvalidReply,
            "键盘电量应答格式不符",
        ));
    }
    let percent = reply[BATTERY_HEADER.len()];
    if percent > 100 {
        return Err(ReadError::new(Failure::InvalidReply, "键盘返回未知电量"));
    }
    let flags = reply[BATTERY_HEADER.len() + 1];
    let power = if flags == 0x10 {
        Power::Charging
    } else {
        Power::Unknown
    };
    Ok(Reading::new(
        Value::reported(percent),
        Kind::Keyboard,
        power,
    ))
}

pub(super) fn query(
    d: &Device,
    generation: &AtomicU64,
    expected: u64,
) -> Result<Reading, ReadError> {
    let deadline = Instant::now() + Duration::from_secs(2);
    let device = feature::OpenDevice::open(
        &d.path,
        FileAccessMode::ReadWrite,
        deadline,
        generation,
        expected,
    )?;
    let hid = &device.0;
    let report = hid
        .CreateFeatureReportById(REPORT_ID)
        .map_err(feature::error)?;
    if hid.VendorId().ok() != Some(d.vendor_id)
        || hid.ProductId().ok() != Some(d.product_id)
        || hid.UsagePage().ok() != Some(d.usage_page)
        || hid.UsageId().ok() != Some(d.usage)
        || report.Id().ok() != Some(REPORT_ID)
        || report.Data().and_then(|data| data.Length()).ok() != Some(REPORT_BYTES as u32)
    {
        return Err(ReadError::new(Failure::Unsupported, "键盘接口未经验证"));
    }

    let mut bytes = [0; REPORT_BYTES];
    bytes[..BATTERY_HEADER.len()].copy_from_slice(&BATTERY_HEADER);
    let writer = DataWriter::new().map_err(feature::error)?;
    writer.WriteBytes(&bytes).map_err(feature::error)?;
    report
        .SetData(&writer.DetachBuffer().map_err(feature::error)?)
        .map_err(feature::error)?;
    feature::check_session(generation, expected, deadline)?;
    let sent = feature::wait(
        hid.SendFeatureReportAsync(&report),
        deadline,
        generation,
        expected,
    )?;
    if sent as usize != REPORT_BYTES {
        return Err(ReadError::from_status(
            Failure::ReadFailed,
            "StatusBatteryRequestSendFailed",
        ));
    }

    let length = device.read(REPORT_ID, &mut bytes, deadline, generation, expected)?;
    parse(&bytes[..length])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wired_reply_checks_header_length_and_percentage() {
        let mut reply = [0; REPORT_BYTES];
        // Captured from a wired G75 V2 with 99% battery and external power.
        reply[..10].copy_from_slice(&[6, 0x87, 0, 0, 1, 0, 2, 0, 99, 0x10]);
        let reading = parse(&reply).unwrap();
        assert_eq!(reading.percent(), Some(99));
        assert_eq!(reading.power, Power::Charging);
        assert_eq!(parse(&reply[..10]).unwrap().percent(), Some(99));
        assert!(parse(&reply[..9]).is_err());
        reply[6] = 1;
        assert!(parse(&reply).is_err());
        reply[6] = 2;
        reply[8] = 101;
        assert!(parse(&reply).is_err());
        reply[8] = 0;
        reply[9] = 0;
        let empty = parse(&reply).unwrap();
        assert_eq!(empty.percent(), Some(0));
        assert_eq!(empty.power, Power::Unknown);
    }
}
