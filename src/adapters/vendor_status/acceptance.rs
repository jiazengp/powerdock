//! Native HID descriptor checks for the explicit hardware tests.
use super::device;
use crate::battery::{Failure, ReadError};
use device::feature::{OpenDevice, check_session, wait};
use std::{
    mem::size_of,
    ptr::{null, null_mut},
    sync::atomic::AtomicU64,
    time::Instant,
};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
use windows_sys::Win32::{
    Devices::HumanInterfaceDevice::*,
    Foundation::INVALID_HANDLE_VALUE,
    Storage::FileSystem::{CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING},
};

const CAP_LIMIT: u16 = 160;
pub(super) const X23_FEATURE_ID: u8 = 0x05;
pub(super) const X23_FEATURE_BYTES: u16 = 136;

pub(super) fn read_x23_feature(
    device: &OpenDevice,
    deadline: Instant,
    generation: &AtomicU64,
) -> Result<Instant, ReadError> {
    check_session(generation, 1, deadline)?;
    let expected_id = u16::from(X23_FEATURE_ID);
    let operation = device.0.GetFeatureReportByIdAsync(expected_id);
    // Use the end of the WinRT submission call as a conservative lower bound.
    let submitted = Instant::now();
    let report = wait(operation, deadline, generation, 1)?;
    if report.Id().ok() != Some(expected_id) {
        return Err(ReadError::new(
            Failure::InvalidReply,
            "Feature reply ID disagrees with the request",
        ));
    }
    let length = report
        .Data()
        .and_then(|data| data.Length())
        .map_err(|error| {
            ReadError::new(
                Failure::InvalidReply,
                format!("Feature reply length unavailable: {error}"),
            )
        })?;
    if length != u32::from(X23_FEATURE_BYTES) {
        return Err(ReadError::new(
            Failure::InvalidReply,
            format!("Feature 0x05 returned {length} bytes, expected {X23_FEATURE_BYTES}"),
        ));
    }
    check_session(generation, 1, deadline)?;
    Ok(submitted)
}

pub(super) struct Apartment;

impl Apartment {
    pub(super) fn initialize() -> Result<Self, String> {
        // SAFETY: initializes this thread's COM apartment; Apartment uninitializes it once on drop.
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
            .ok()
            .map_err(|error| {
                format!("Could not initialize the Windows device apartment: {error}")
            })?;
        Ok(Self)
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: paired with the successful CoInitializeEx in Apartment::initialize on this thread.
        unsafe { CoUninitialize() };
    }
}

pub(super) struct Descriptor(PHIDP_PREPARSED_DATA);

impl Drop for Descriptor {
    fn drop(&mut self) {
        // SAFETY: Descriptor owns the preparsed data and frees it exactly once.
        unsafe { HidD_FreePreparsedData(self.0) };
    }
}

impl Descriptor {
    pub(super) fn declares(&self, kind: HIDP_REPORT_TYPE, report_id: u8, bytes: u16) -> bool {
        if !(1..=CAP_LIMIT).contains(&bytes) {
            return false;
        }
        let mut buffer = [0; CAP_LIMIT as usize];
        // SAFETY: buffer is CAP_LIMIT octets and the API is told its exact length.
        (unsafe {
            HidP_InitializeReportForID(
                kind,
                report_id,
                self.0,
                buffer.as_mut_ptr(),
                u32::from(bytes),
            )
        }) == HIDP_STATUS_SUCCESS
    }
}

pub(super) fn open_verified(
    endpoint: &device::Device,
    access: u32,
) -> Result<(device::Handle, Descriptor), String> {
    // SAFETY: endpoint.path is a NUL-terminated wide string owned by the caller.
    let raw = unsafe {
        CreateFileW(
            endpoint.path.as_ptr(),
            access,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            null(),
            OPEN_EXISTING,
            0,
            null_mut(),
        )
    };
    if raw == INVALID_HANDLE_VALUE {
        return Err(format!(
            "HID collection open failed: {}",
            std::io::Error::last_os_error()
        ));
    }
    let handle = device::Handle(raw);
    let mut attributes = HIDD_ATTRIBUTES {
        Size: size_of::<HIDD_ATTRIBUTES>() as u32,
        ..Default::default()
    };
    // SAFETY: handle.0 is a live HID handle and attributes is a writable local with Size set.
    if !unsafe { HidD_GetAttributes(handle.0, &mut attributes) }
        || (attributes.VendorID, attributes.ProductID) != (endpoint.vendor_id, endpoint.product_id)
    {
        return Err("The selected HID identity changed".into());
    }
    let mut preparsed = 0;
    // SAFETY: handle.0 is live and preparsed is handed to the Descriptor guard.
    if !unsafe { HidD_GetPreparsedData(handle.0, &mut preparsed) } {
        return Err("The selected HID descriptor is unavailable".into());
    }
    let descriptor = Descriptor(preparsed);
    let mut caps = HIDP_CAPS::default();
    // SAFETY: descriptor.0 stays valid until the Descriptor guard drops.
    if unsafe { HidP_GetCaps(descriptor.0, &mut caps) } != HIDP_STATUS_SUCCESS
        || (caps.UsagePage, caps.Usage) != (endpoint.usage_page, endpoint.usage)
        || (
            caps.InputReportByteLength,
            caps.OutputReportByteLength,
            caps.FeatureReportByteLength,
        ) != (
            endpoint.input_bytes,
            endpoint.output_bytes,
            endpoint.feature_bytes,
        )
    {
        return Err("The selected HID descriptor changed".into());
    }
    Ok((handle, descriptor))
}
