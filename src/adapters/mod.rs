pub(crate) mod controllers;
pub(crate) mod device;
pub(crate) mod gatt;
pub(crate) mod hid_standard;
pub(crate) mod hidpp;
pub(crate) mod local_hid;
pub(crate) mod mchose;
pub(crate) mod protocol_registry;
mod protocol_table;
pub(crate) mod sennheiser;
pub(crate) mod steelseries;
pub(crate) mod system;
pub(crate) mod vendor_status;

use crate::{
    battery::Source,
    settings::{Profile, Reader},
};

/// Adapter-owned settings gate for one stable battery source ID.
#[derive(Clone, Copy)]
pub(crate) struct SourcePolicy {
    pub(crate) reader: Reader,
    /// Any enabled profile admits this source; empty means reader-only.
    pub(crate) enabled_by: &'static [Profile],
    /// Profiles whose state can change runtime behavior or explain diagnostics.
    pub(crate) affected_by: &'static [Profile],
    /// Compiled template shown by compatibility diagnostics.
    pub(crate) compiled_profile: &'static str,
}

impl SourcePolicy {
    const fn new(
        reader: Reader,
        enabled_by: &'static [Profile],
        affected_by: &'static [Profile],
        compiled_profile: &'static str,
    ) -> Self {
        Self {
            reader,
            enabled_by,
            affected_by,
            compiled_profile,
        }
    }

    pub(crate) const fn policy(
        reader: Reader,
        enabled_by: &'static [Profile],
        affected_by: &'static [Profile],
    ) -> Self {
        Self::new(reader, enabled_by, affected_by, "")
    }

    pub(crate) const fn assessed(
        reader: Reader,
        profiles: &'static [Profile],
        compiled_profile: &'static str,
    ) -> Self {
        Self::new(reader, profiles, profiles, compiled_profile)
    }

    pub(crate) const fn reader_only(reader: Reader) -> Self {
        Self::new(reader, &[], &[], "")
    }
}

/// The adapter registry owns brand and protocol behavior; generic layers only
/// dispatch through these stable source IDs.
pub(crate) fn source_policy(source: Source) -> Option<SourcePolicy> {
    Some(match source {
        Source::LocalHid => SourcePolicy::reader_only(Reader::LocalHid),
        Source::SteelSeries => steelseries::SOURCE_POLICY,
        Source::LogitechHidpp => hidpp::SOURCE_POLICY,
        Source::HidStandard => hid_standard::SOURCE_POLICY,
        Source::VendorHidStatus => vendor_status::SOURCE_POLICY,
        Source::Mchose | Source::MchoseUsb | Source::MchoseKeyboard | Source::MchoseKeyboardUsb => {
            return mchose::source_policy(source);
        }
        Source::Sennheiser => sennheiser::SOURCE_POLICY,
        Source::BluetoothGatt => gatt::SOURCE_POLICY,
        Source::Wgi => SourcePolicy::reader_only(Reader::Wgi),
        Source::XInput => SourcePolicy::reader_only(Reader::XInput),
        Source::Windows => SourcePolicy::reader_only(Reader::WindowsMetadata),
        Source::Preview | Source::Detected | Source::Unknown => return None,
    })
}

pub(crate) fn protocol_fingerprint(device: &device::Device) -> Option<protocol_table::Fingerprint> {
    mchose::profiles::protocol_fingerprint(device)
        .or_else(|| steelseries::protocol_fingerprint(device))
        .or_else(|| vendor_status::protocol_fingerprint(device))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_real_source_has_one_reader_policy_and_preview_metadata_does_not() {
        for (source, reader) in [
            (Source::LogitechHidpp, Reader::LogitechHidpp),
            (Source::HidStandard, Reader::HidStandard),
            (Source::Wgi, Reader::Wgi),
            (Source::XInput, Reader::XInput),
            (Source::Mchose, Reader::MchoseHid),
            (Source::MchoseUsb, Reader::MchoseUsbHid),
            (Source::MchoseKeyboard, Reader::MchoseKeyboardHid),
            (Source::MchoseKeyboardUsb, Reader::MchoseKeyboardHid),
            (Source::Sennheiser, Reader::SennheiserGaia),
            (Source::BluetoothGatt, Reader::BluetoothGatt),
            (Source::Windows, Reader::WindowsMetadata),
            (Source::SteelSeries, Reader::SteelseriesHid),
            (Source::VendorHidStatus, Reader::VendorHidStatus),
            (Source::LocalHid, Reader::LocalHid),
        ] {
            assert_eq!(
                source_policy(source)
                    .expect("real source has a policy")
                    .reader,
                reader
            );
            assert_eq!(Reader::for_source(source), Some(reader));
        }
        for source in [Source::Preview, Source::Detected, Source::Unknown] {
            assert!(source_policy(source).is_none(), "{source:?}");
        }
    }
}
