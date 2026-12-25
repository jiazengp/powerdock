//! Native descriptor metadata only; never reads input or feature reports.
use super::*;
use crate::adapters::device;

pub(super) struct Metadata {
    handle: HANDLE,
    pub(super) preparsed: PHIDP_PREPARSED_DATA,
    caps: HIDP_CAPS,
}
impl Drop for Metadata {
    fn drop(&mut self) {
        // SAFETY: Metadata owns both the preparsed data and the HID handle and releases each exactly once.
        unsafe {
            HidD_FreePreparsedData(self.preparsed);
            CloseHandle(self.handle);
        }
    }
}
impl Metadata {
    pub(super) fn open(path: &[u16]) -> Result<Self, ReadError> {
        // SAFETY: path is NUL-terminated, every buffer is a local, and failures close the raw handle before returning.
        unsafe {
            let handle = CreateFileW(
                path.as_ptr(),
                0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                null(),
                OPEN_EXISTING,
                0,
                null_mut(),
            );
            if handle == INVALID_HANDLE_VALUE {
                return Err(match GetLastError() {
                    ERROR_ACCESS_DENIED => ReadError::from_status(
                        Failure::AccessDenied,
                        "StatusHidFeatureAccessDenied",
                    ),
                    ERROR_SHARING_VIOLATION => {
                        ReadError::from_status(Failure::Busy, "StatusHidFeatureBusy")
                    }
                    ERROR_FILE_NOT_FOUND | ERROR_DEVICE_NOT_CONNECTED => ReadError::from_status(
                        Failure::Disconnected,
                        "StatusHidFeatureDisconnected",
                    ),
                    _ => {
                        ReadError::from_status(Failure::Unsupported, "StatusHidFeatureUnavailable")
                    }
                });
            }
            let mut preparsed = 0;
            if !HidD_GetPreparsedData(handle, &mut preparsed) {
                CloseHandle(handle);
                return Err(ReadError::from_status(
                    Failure::Unsupported,
                    "StatusHidFeatureUnavailable",
                ));
            }
            let mut metadata = Self {
                handle,
                preparsed,
                caps: zeroed(),
            };
            if HidP_GetCaps(preparsed, &mut metadata.caps) != HIDP_STATUS_SUCCESS {
                return Err(ReadError::from_status(
                    Failure::Unsupported,
                    "StatusHidFeatureUnavailable",
                ));
            }
            Ok(metadata)
        }
    }

    pub(super) fn fields(&self) -> Result<Vec<Field>, ReadError> {
        let mut result = Vec::new();
        for (report_type, mut count, bytes) in [
            (
                ReportType::Feature,
                self.caps.NumberFeatureValueCaps,
                self.caps.FeatureReportByteLength,
            ),
            (
                ReportType::Input,
                self.caps.NumberInputValueCaps,
                self.caps.InputReportByteLength,
            ),
        ] {
            if count == 0 {
                continue;
            }
            if count > MAX_CAPS {
                return Err(ReadError::from_status(
                    Failure::Unsupported,
                    "StatusHidFeatureUnavailable",
                ));
            }
            let mut caps = vec![HIDP_VALUE_CAPS::default(); usize::from(count)];
            // SAFETY: caps is allocated for Number*ValueCaps entries and count was clamped to MAX_CAPS.
            let status = unsafe {
                HidP_GetValueCaps(
                    report_type.native(),
                    caps.as_mut_ptr(),
                    &mut count,
                    self.preparsed,
                )
            };
            if status != HIDP_STATUS_SUCCESS || usize::from(count) > caps.len() {
                return Err(ReadError::from_status(
                    Failure::Unsupported,
                    "StatusHidFeatureUnavailable",
                ));
            }
            for cap in &caps[..usize::from(count)] {
                if let Some(field) = Field::from_cap(cap, report_type, bytes)
                    && !result.contains(&field)
                {
                    result.push(field);
                }
                if result.len() > MAX_FIELDS {
                    return Err(ReadError::from_status(
                        Failure::Unsupported,
                        "StatusHidFeatureUnavailable",
                    ));
                }
            }
        }
        Ok(result)
    }
}

/// Inspect one descriptor without querying battery reports. Discovery and the
/// compatibility inventory share exactly the same field qualification.
pub(crate) fn inspect(native: &device::Device) -> Result<Option<Device>, ReadError> {
    let metadata = Metadata::open(&native.path)?;
    let fields = metadata.fields()?;
    if fields.is_empty() {
        return Ok(None);
    }
    Ok(Some(Device {
        id: battery::key("hid-standard", &String::from_utf16_lossy(&native.path)),
        name: if native.product.is_empty() {
            crate::i18n::text("StandardHid")
        } else {
            native.product.clone()
        },
        associated: false,
        container: native.container.clone(),
        kind: native.kind(),
        path: native.path.clone(),
        fields,
    }))
}

#[allow(clippy::unnecessary_wraps)] // Adapter entry points share one fallible signature.
pub fn enumerate_from(interfaces: &[device::Device]) -> Result<Vec<Device>, String> {
    Ok(interfaces
        .iter()
        .filter_map(|native| inspect(native).ok().flatten())
        .map(|mut battery| {
            if battery.kind == Kind::Other
                && let Some(container) = battery.container.as_deref()
                && crate::adapters::system::peripheral_container(container)
            {
                battery.kind = device::common_kind(
                    interfaces
                        .iter()
                        .filter(|d| d.container.as_deref() == Some(container)),
                );
            }
            battery
        })
        .collect())
}
