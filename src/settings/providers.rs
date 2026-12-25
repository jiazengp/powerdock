//! Compiled reader/profile registry and effective provider eligibility.
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, clap::ValueEnum,
)]
#[serde(rename_all = "snake_case")]
#[value(rename_all = "snake_case")]
pub enum Reader {
    LogitechHidpp,
    HidStandard,
    Wgi,
    #[value(name = "xinput")]
    #[serde(rename = "xinput")]
    XInput,
    MchoseHid,
    MchoseUsbHid,
    MchoseKeyboardHid,
    SennheiserGaia,
    BluetoothGatt,
    WindowsMetadata,
    SteelseriesHid,
    VendorHidStatus,
    LocalHid,
}
impl Reader {
    pub fn all() -> &'static [Self] {
        <Self as clap::ValueEnum>::value_variants()
    }
    /// Public control IDs are stable and match the persisted enum names.
    pub fn id(self) -> &'static str {
        match self {
            Self::SteelseriesHid => "steelseries_hid",
            Self::VendorHidStatus => "vendor_hid_status",
            Self::LocalHid => "local_hid",
            Self::LogitechHidpp => "logitech_hidpp",
            Self::HidStandard => "hid_standard",
            Self::Wgi => "wgi",
            Self::XInput => "xinput",
            Self::MchoseHid => "mchose_hid",
            Self::MchoseUsbHid => "mchose_usb_hid",
            Self::MchoseKeyboardHid => "mchose_keyboard_hid",
            Self::SennheiserGaia => "sennheiser_gaia",
            Self::BluetoothGatt => "bluetooth_gatt",
            Self::WindowsMetadata => "windows_metadata",
        }
    }
    pub fn for_source(source: crate::battery::Source) -> Option<Self> {
        crate::adapters::source_policy(source).map(|policy| policy.reader)
    }
}
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, clap::ValueEnum,
)]
#[serde(rename_all = "snake_case")]
#[value(rename_all = "snake_case")]
pub enum Profile {
    LogitechHidppExperimental,
    HidStandardExperimental,
    Bas11Experimental,
    MchoseA7,
    MchoseYjxExperimental,
    MchoseKeyboard,
    MchoseSinowealthExperimental,
    SennheiserMomentum4,
    SennheiserFamilyExperimental,
    SteelseriesDirectExperimental,
    RapooVt9Pro1kExperimental,
    EweadnX23ProReceiverExperimental,
}
impl Profile {
    pub fn all() -> &'static [Self] {
        <Self as clap::ValueEnum>::value_variants()
    }
    pub fn experimental_variants() -> Vec<Self> {
        Self::all()
            .iter()
            .copied()
            .filter(|p| p.experimental())
            .collect()
    }
    pub fn experimental(self) -> bool {
        matches!(
            self,
            Self::SteelseriesDirectExperimental
                | Self::RapooVt9Pro1kExperimental
                | Self::EweadnX23ProReceiverExperimental
                | Self::MchoseYjxExperimental
                | Self::SennheiserFamilyExperimental
                | Self::MchoseSinowealthExperimental
                | Self::Bas11Experimental
                | Self::HidStandardExperimental
                | Self::LogitechHidppExperimental
        )
    } // Experimental profiles are never enabled by default.
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ProviderPreferences {
    pub disabled_readers: BTreeSet<Reader>,
    pub disabled_profiles: BTreeSet<Profile>,
    pub enabled_experimental: BTreeSet<Profile>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub local_profiles: Vec<crate::adapters::local_hid::LocalProfile>,
}
impl ProviderPreferences {
    pub fn valid(&self) -> bool {
        crate::adapters::local_hid::valid_profiles(&self.local_profiles)
            && self.enabled_experimental.iter().all(|p| p.experimental())
    }
    pub fn reader(&self, reader: Reader) -> bool {
        !self.disabled_readers.contains(&reader)
    }
    pub fn profile(&self, profile: Profile) -> bool {
        !self.disabled_profiles.contains(&profile)
            && (!profile.experimental() || self.enabled_experimental.contains(&profile))
    }

    pub fn set_profile(&mut self, profile: Profile, enabled: bool) {
        if enabled {
            self.disabled_profiles.remove(&profile);
            if profile.experimental() {
                self.enabled_experimental.insert(profile);
            }
        } else {
            self.enabled_experimental.remove(&profile);
            if profile.experimental() {
                // Experimental profiles are never on by default, so a disabled
                // latch would only keep retired IDs alive in settings.
                self.disabled_profiles.remove(&profile);
            } else {
                self.disabled_profiles.insert(profile);
            }
        }
    }
    pub fn source(&self, source: crate::battery::Source) -> bool {
        use crate::battery::Source;
        if source == Source::LocalHid {
            return self.reader(Reader::LocalHid)
                && self.local_profiles.iter().any(|profile| profile.enabled);
        }
        let Some(policy) = crate::adapters::source_policy(source) else {
            return true;
        };
        self.reader(policy.reader)
            && (policy.enabled_by.is_empty()
                || policy
                    .enabled_by
                    .iter()
                    .any(|profile| self.profile(*profile)))
    }
    pub(crate) fn vendor_status_enabled(
        &self,
        protocol: crate::adapters::vendor_status::Protocol,
    ) -> bool {
        crate::adapters::vendor_status::device_enabled(protocol, self)
    }
    pub fn mouse_device_enabled(&self, device: &crate::adapters::device::Device) -> bool {
        crate::adapters::mchose::mouse_device_enabled(device, self)
    }
    pub fn keyboard_device_enabled(&self, device: &crate::adapters::device::Device) -> bool {
        crate::adapters::mchose::keyboard_device_enabled(device, self)
    }
    pub fn changed_for(&self, next: &Self, sources: &[crate::battery::Source]) -> bool {
        sources.iter().any(|source| {
            self.source(*source) != next.source(*source)
                || crate::adapters::source_policy(*source).is_some_and(|policy| {
                    policy
                        .affected_by
                        .iter()
                        .any(|profile| self.profile(*profile) != next.profile(*profile))
                })
        })
    }
}
