//! Shared bounded Output -> Input transaction for compiled codecs.
use super::{Device, Handle, Reply};
use crate::battery::{ReadError, Reading};
use std::{
    mem::size_of,
    sync::atomic::{AtomicU64, Ordering},
    time::Instant,
};
use windows_sys::Win32::Devices::HumanInterfaceDevice::*;
#[cfg(test)]
mod tests;

struct Descriptor(PHIDP_PREPARSED_DATA);
impl Drop for Descriptor {
    fn drop(&mut self) {
        // SAFETY: Descriptor owns the preparsed data returned by HidD_GetPreparsedData and frees it once.
        unsafe {
            HidD_FreePreparsedData(self.0);
        }
    }
}

pub(in crate::adapters) fn query(
    device: &Device,
    report_id: u8,
    request: Vec<u8>,
    epoch: &AtomicU64,
    expected: u64,
    deadline: Instant,
    mut parse: impl FnMut(&[u8]) -> Result<Option<Reading>, ReadError>,
) -> Result<Reading, ReadError> {
    let check = || -> Result<(), ReadError> {
        if epoch.load(Ordering::Acquire) != expected {
            Err("cancelled: HID transaction epoch".into())
        } else if Instant::now() >= deadline {
            Err("timeout: HID transaction deadline".into())
        } else {
            Ok(())
        }
    };
    check()?;
    if request.len() != usize::from(device.output_bytes) || request.first() != Some(&report_id) {
        return Err("unsupported: HID request shape".into());
    }
    let handle = Handle::open_status(device, "StatusHidStatusAccessFailed")?;
    let mut attributes = HIDD_ATTRIBUTES {
        Size: size_of::<HIDD_ATTRIBUTES>() as u32,
        ..Default::default()
    };
    // SAFETY: handle.0 is a live HID handle and attributes is a writable local whose Size field is already set.
    if !unsafe { HidD_GetAttributes(handle.0, &mut attributes) }
        || attributes.VendorID != device.vendor_id
        || attributes.ProductID != device.product_id
    {
        return Err("unsupported: HID endpoint identity changed".into());
    }
    let mut preparsed = 0;
    // SAFETY: handle.0 is live and preparsed is only written by the API, then handed to the Descriptor guard.
    if !unsafe { HidD_GetPreparsedData(handle.0, &mut preparsed) } {
        return Err("unsupported: HID descriptor unavailable".into());
    }
    let descriptor = Descriptor(preparsed);
    let mut caps = HIDP_CAPS::default();
    // SAFETY: descriptor.0 stays valid until the Descriptor guard drops and caps is a live writable buffer.
    if unsafe { HidP_GetCaps(descriptor.0, &mut caps) } != HIDP_STATUS_SUCCESS
        || caps.UsagePage != device.usage_page
        || caps.Usage != device.usage
        || caps.InputReportByteLength != device.input_bytes
        || caps.OutputReportByteLength != device.output_bytes
        || caps.FeatureReportByteLength != device.feature_bytes
    {
        return Err("unsupported: HID descriptor changed".into());
    }
    let mut input = vec![0; usize::from(caps.InputReportByteLength)];
    let mut output = vec![0; usize::from(caps.OutputReportByteLength)];
    for (kind, buffer) in [(HidP_Input, &mut input), (HidP_Output, &mut output)] {
        // SAFETY: both buffers are exactly the report byte lengths returned by HidP_GetCaps.
        if unsafe {
            HidP_InitializeReportForID(
                kind,
                report_id,
                descriptor.0,
                buffer.as_mut_ptr(),
                buffer.len() as u32,
            )
        } != HIDP_STATUS_SUCCESS
        {
            return Err("unsupported: HID report ID not declared".into());
        }
    }
    check()?;
    handle.flush("StatusHidStatusFlushFailed")?;
    let output_len = request.len();
    let (mut read, written) = Reply::request(&handle, input, request, deadline, check)?;
    if written != output_len {
        return Err("invalid_reply: incomplete HID output".into());
    }
    for _ in 0..8 {
        let bytes = read.next_frame()?;
        if bytes.is_empty() {
            return Err("disconnected: HID status closed".into());
        }
        if let Some(reading) = parse(bytes)? {
            check()?;
            return Ok(reading);
        }
    }
    Err("invalid_reply: HID status frame budget".into())
}
