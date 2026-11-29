//! Bounded HID feature exchanges with WinRT-owned buffers.
use crate::battery::{Failure, ReadError};
use std::{
    sync::atomic::{AtomicU64, Ordering},
    time::Instant,
};
use windows::{
    Devices::HumanInterfaceDevice::HidDevice,
    Storage::{FileAccessMode, Streams::DataReader},
    core::{HRESULT, HSTRING, RuntimeType},
};
use windows_future::IAsyncOperation;
use windows_sys::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_DEVICE_NOT_CONNECTED, ERROR_FILE_NOT_FOUND, ERROR_SHARING_VIOLATION,
};

pub struct OpenDevice(pub HidDevice);
impl Drop for OpenDevice {
    fn drop(&mut self) {
        let _ = self.0.Close();
    }
}
impl OpenDevice {
    pub fn open(
        path: &[u16],
        access: FileAccessMode,
        deadline: Instant,
        generation: &AtomicU64,
        expected: u64,
    ) -> Result<Self, ReadError> {
        check_session(generation, expected, deadline)?;
        let end = path.iter().position(|c| *c == 0).unwrap_or(path.len());
        wait(
            HidDevice::FromIdAsync(&HSTRING::from_wide(&path[..end]), access),
            deadline,
            generation,
            expected,
        )
        .map(Self)
    }

    pub fn read(
        &self,
        report_id: u16,
        bytes: &mut [u8],
        deadline: Instant,
        generation: &AtomicU64,
        expected: u64,
    ) -> Result<usize, ReadError> {
        check_session(generation, expected, deadline)?;
        let report = wait(
            self.0.GetFeatureReportByIdAsync(report_id),
            deadline,
            generation,
            expected,
        )?;
        if report.Id().ok() != Some(report_id) {
            return Err(ReadError::from_status(
                Failure::InvalidReply,
                "StatusHidFeatureIdMismatch",
            ));
        }
        let buffer = report.Data().map_err(|_| {
            ReadError::from_status(Failure::InvalidReply, "StatusHidFeatureDataUnavailable")
        })?;
        let length = buffer
            .Length()
            .ok()
            .map(|len| len as usize)
            .filter(|length| *length <= bytes.len())
            .ok_or_else(|| {
                ReadError::from_status(Failure::InvalidReply, "StatusHidFeatureInvalidLength")
            })?;
        let reader = DataReader::FromBuffer(&buffer).map_err(|_| {
            ReadError::from_status(Failure::InvalidReply, "StatusHidFeatureUnreadableBuffer")
        })?;
        reader.ReadBytes(&mut bytes[..length]).map_err(|_| {
            ReadError::from_status(Failure::InvalidReply, "StatusHidFeatureTruncated")
        })?;
        check_session(generation, expected, deadline)?;
        Ok(length)
    }
}

pub fn check_session(
    generation: &AtomicU64,
    expected: u64,
    deadline: Instant,
) -> Result<(), ReadError> {
    if generation.load(Ordering::Acquire) != expected {
        Err(ReadError::from_status(
            Failure::Cancelled,
            "StatusHidSessionChanged",
        ))
    } else if Instant::now() >= deadline {
        Err(ReadError::from_status(
            Failure::Timeout,
            "StatusHidQueryTimeout",
        ))
    } else {
        Ok(())
    }
}

pub fn error(error: windows::core::Error) -> ReadError {
    async_error(Some(error.code().0))
}

fn async_error(hresult: Option<i32>) -> ReadError {
    const ACCESS_DENIED: i32 = HRESULT::from_win32(ERROR_ACCESS_DENIED).0;
    const SHARING_VIOLATION: i32 = HRESULT::from_win32(ERROR_SHARING_VIOLATION).0;
    const DEVICE_NOT_CONNECTED: i32 = HRESULT::from_win32(ERROR_DEVICE_NOT_CONNECTED).0;
    const FILE_NOT_FOUND: i32 = HRESULT::from_win32(ERROR_FILE_NOT_FOUND).0;
    let (code, status) = match hresult {
        Some(ACCESS_DENIED) => (Failure::AccessDenied, "StatusHidFeatureAccessDenied"),
        Some(SHARING_VIOLATION) => (Failure::Busy, "StatusHidFeatureBusy"),
        Some(DEVICE_NOT_CONNECTED | FILE_NOT_FOUND) => {
            (Failure::Disconnected, "StatusHidFeatureDisconnected")
        }
        _ => (Failure::Unsupported, "StatusHidFeatureUnavailable"),
    };
    ReadError::from_status(code, status)
}

pub fn wait<T: RuntimeType>(
    operation: windows::core::Result<IAsyncOperation<T>>,
    deadline: Instant,
    generation: &AtomicU64,
    expected: u64,
) -> Result<T, ReadError> {
    let operation = operation.map_err(error)?;
    // The shared wait handles cancellation. Keep the HRESULT for classifying HID failures.
    crate::winrt::wait(Ok(operation.clone()), deadline, generation, expected).map_err(|_| {
        check_session(generation, expected, deadline)
            .err()
            .unwrap_or_else(|| async_error(operation.ErrorCode().ok().map(|code| code.0)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transport_errors_do_not_mislabel_every_failure_as_access_denied() {
        for (hresult, code) in [
            (Some(0x80070005u32 as i32), Failure::AccessDenied),
            (Some(0x80070020u32 as i32), Failure::Busy),
            (Some(0x8007048fu32 as i32), Failure::Disconnected),
            (Some(0x80070002u32 as i32), Failure::Disconnected),
            (Some(0), Failure::Unsupported),
            (None, Failure::Unsupported),
        ] {
            assert_eq!(async_error(hresult).code(), code);
        }
    }
}
