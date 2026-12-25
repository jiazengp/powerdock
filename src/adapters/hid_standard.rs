//! Descriptor-driven HID Battery Strength (Generic Device Controls 06/20).
//!
//! Discovery opens metadata handles only. Acquisition uses WinRT-owned async
//! Feature reports: no Input subscription/read, writes, or guessed report IDs.
//! Native HidD_GetFeature / synchronous hidapi are deliberately not used: a
//! cancelled native OVERLAPPED cannot safely be freed before driver completion.
mod discovery;
mod field;
use super::device::feature::{OpenDevice, check_session};
use discovery::Metadata;
pub use discovery::enumerate_from;
pub(crate) use discovery::inspect;
use field::{Field, ReportType};

use crate::adapters::SourcePolicy;
use crate::battery::{self, Failure, Kind, Level, Power, ReadError, Reading, Value};
use crate::settings::{Profile, Reader};
use std::{
    fmt,
    mem::zeroed,
    ptr::{null, null_mut},
    sync::atomic::AtomicU64,
    time::{Duration, Instant},
};
use windows::Storage::FileAccessMode;
use windows_sys::Win32::{Devices::HumanInterfaceDevice::*, Foundation::*, Storage::FileSystem::*};

const PAGE: u16 = 0x06;
const USAGE: u16 = 0x20;
const MAX_CAPS: u16 = 512;
const MAX_FIELDS: usize = 16;
const MAX_REPORT: u16 = 1024;

pub(crate) const SOURCE_POLICY: SourcePolicy = SourcePolicy::policy(
    Reader::HidStandard,
    &[Profile::HidStandardExperimental],
    &[Profile::HidStandardExperimental],
);

#[derive(Clone, PartialEq, Eq)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub container: Option<String>,
    pub kind: Kind,
    pub associated: bool,
    path: Vec<u16>,
    fields: Vec<Field>,
}
impl fmt::Debug for Device {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Opaque identity and descriptor facts are safe; never log the raw path.
        f.debug_struct("HidBatteryDevice")
            .field("id", &self.id)
            .field("name", &self.name)
            .field("container", &self.container)
            .field("kind", &self.kind)
            .field("fields", &self.fields)
            .finish()
    }
}

impl Device {
    pub(crate) fn matches_interface(&self, changed: &[String]) -> bool {
        super::device::matches_interface_path(&self.path, changed)
    }

    #[cfg(test)]
    pub(crate) fn test_route(path: &str) -> Self {
        let mut device = Self::test_associated("synthetic", "hid-route");
        device.container = None;
        device.associated = false;
        device.path = path.encode_utf16().chain(Some(0)).collect();
        device
    }

    #[cfg(test)]
    pub(crate) fn test_associated(container: &str, route: &str) -> Self {
        Self {
            id: route.into(),
            name: container.into(),
            container: Some(container.into()),
            associated: true,
            kind: Kind::Mouse,
            path: Vec::new(),
            fields: vec![Field {
                report_type: ReportType::Feature,
                report_id: 0,
                report_bytes: 2,
                link: 0,
                bits: 8,
                min: 0,
                max: 100,
                has_null: false,
            }],
        }
    }
    pub fn feature_readable(&self) -> bool {
        self.fields
            .iter()
            .filter(|f| f.report_type == ReportType::Feature)
            .count()
            == 1
    }
    pub fn query(&self, generation: &AtomicU64, expected: u64) -> Result<Reading, ReadError> {
        let deadline = Instant::now() + Duration::from_secs(2);
        check_session(generation, expected, deadline)?;
        let features: Vec<_> = self
            .fields
            .iter()
            .filter(|f| f.report_type == ReportType::Feature)
            .collect();
        // Multiple Battery Strength fields may describe different batteries.
        // Leave component identity to a future reader rather than collapse them.
        if features.len() != 1 {
            let key = if features.is_empty() {
                "StatusHidInputOnly"
            } else {
                "StatusHidMultipleBatteries"
            };
            return Err(ReadError::from_status(Failure::Unsupported, key));
        }
        let field = features[0];
        let metadata = Metadata::open(&self.path)?;
        if metadata.fields()? != self.fields {
            return Err(ReadError::from_status(
                Failure::Cancelled,
                "StatusHidSessionChanged",
            ));
        }
        let device = OpenDevice::open(
            &self.path,
            FileAccessMode::Read,
            deadline,
            generation,
            expected,
        )?;
        let mut bytes = vec![0; usize::from(field.report_bytes)];
        let length = device.read(
            u16::from(field.report_id),
            &mut bytes,
            deadline,
            generation,
            expected,
        )?;
        if length != bytes.len() {
            return Err(ReadError::from_status(
                Failure::InvalidReply,
                "StatusHidFeatureInvalidLength",
            ));
        }
        let value = field.decode(metadata.preparsed, &bytes)?;
        check_session(generation, expected, deadline)?;
        Ok(Reading::new(value, self.kind, Power::Unknown))
    }
}

#[cfg(test)]
mod tests;
