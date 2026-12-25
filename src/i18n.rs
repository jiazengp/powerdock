//! Shared catalog: rust-i18n in the host, generated standard MRT resources in WinUI.
#[cfg(test)]
#[path = "../build_support/locales.rs"]
mod catalog;

use crate::battery::Kind;
use serde::{Deserialize, Serialize};
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, clap::ValueEnum)]
pub enum Language {
    #[default]
    #[serde(rename = "system")]
    #[value(name = "system")]
    System,
    #[serde(rename = "zh-CN")]
    #[value(name = "zh-CN")]
    Chinese,
    #[serde(rename = "en-US")]
    #[value(name = "en-US")]
    English,
}
impl Language {
    pub fn locale(self) -> &'static str {
        match self {
            Self::Chinese => "zh-CN",
            Self::English => "en-US",
            Self::System => {
                // SAFETY: GetUserDefaultUILanguage takes no pointers and returns the calling user's language id.
                if unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() } & 0x03ff
                    == 4
                {
                    "zh-CN"
                } else {
                    "en-US"
                }
            }
        }
    }
}
pub fn set_language(language: Language) {
    rust_i18n::set_locale(language.locale());
}
pub fn text(key: &str) -> String {
    rust_i18n::t!(key).to_string()
}
pub fn device_kind(kind: Kind) -> String {
    text(match kind {
        Kind::Mouse => "DeviceKindMouse",
        Kind::Keyboard => "DeviceKindKeyboard",
        Kind::Headset => "DeviceKindHeadset",
        Kind::Gamepad => "DeviceKindGamepad",
        Kind::Phone => "DeviceKindPhone",
        Kind::Other => "DeviceKindOther",
    })
}
pub fn source(source: crate::battery::Source) -> String {
    text(source_key(source))
}
pub fn power(power: crate::battery::Power) -> String {
    text(power_key(power))
}
fn source_key(source: crate::battery::Source) -> &'static str {
    use crate::battery::Source;
    match source {
        Source::SteelSeries => "StatusExperimentalMouseSource",
        Source::VendorHidStatus => "StatusVendorHidSource",
        Source::LocalHid => "StatusLocalHidSource",
        Source::LogitechHidpp => "StatusWirelessHidSource",
        Source::HidStandard => "StandardHid",
        Source::Wgi => "WgiSource",
        Source::XInput => "XinputSource",
        Source::Mchose => "StatusMouseWirelessSource",
        Source::MchoseUsb => "StatusMouseUsbSource",
        Source::MchoseKeyboard => "Status012",
        Source::MchoseKeyboardUsb => "StatusKeyboardUsbSource",
        Source::Sennheiser => "Status013",
        Source::BluetoothGatt => "Status011",
        Source::Windows => "Status010",
        Source::Preview => "Status015",
        Source::Detected => "Status014",
        Source::Unknown => "Status016",
    }
}
fn power_key(power: crate::battery::Power) -> &'static str {
    use crate::battery::Power;
    match power {
        Power::Battery => "Status002",
        Power::Charging => "Status001",
        Power::Full => "Status003",
        Power::Unknown => "Status004",
        Power::Inactive => "InactiveDischarge",
    }
}
/// Internal protocol errors retain their stable identifiers; translate at presentation time.
pub fn status(value: &str) -> String {
    if value.contains(" · ") {
        return value
            .split(" · ")
            .map(status)
            .collect::<Vec<_>>()
            .join(" · ");
    }
    if let Some((prefix, detail)) = value.split_once('：').or_else(|| value.split_once(':')) {
        let prefix = prefix.trim();
        let detail = detail.trim_start();
        if let Some(key) = failure_key(prefix) {
            return format!("{}: {}", text(key), status(detail));
        }
    }
    value.to_owned()
}

fn failure_key(prefix: &str) -> Option<&'static str> {
    Some(match prefix {
        "busy" => "FailureBusy",
        "sleep_suspected" => "FailureSleepSuspected",
        "timeout" => "FailureTimeout",
        "access_denied" => "FailureAccessDenied",
        "unsupported" => "FailureUnsupported",
        "cancelled" => "FailureCancelled",
        "budget_deferred" => "FailureBudgetDeferred",
        "disconnected" => "FailureDisconnected",
        "invalid_reply" => "FailureInvalidReply",
        "read_failed" => "FailureReadFailed",
        _ => return None,
    })
}
#[cfg(test)]
mod tests {
    #[test]
    fn vendor_source_translates_inside_the_selected_device_status() {
        assert_eq!(
            source_key(crate::battery::Source::VendorHidStatus),
            "StatusVendorHidSource"
        );
        assert_eq!(
            source(crate::battery::Source::VendorHidStatus),
            "HID battery status (experimental)"
        );
    }

    #[test]
    fn experimental_mouse_source_is_reachable_through_status_translation() {
        assert_eq!(
            source_key(crate::battery::Source::SteelSeries),
            "StatusExperimentalMouseSource"
        );
        assert_eq!(
            source(crate::battery::Source::SteelSeries),
            "Mouse battery · experimental"
        );
    }

    use super::*;
    #[test]
    fn protocol_failure_prefixes_have_translation_keys() {
        for prefix in "busy sleep_suspected timeout access_denied unsupported cancelled \
            budget_deferred disconnected invalid_reply read_failed"
            .split_whitespace()
        {
            assert!(failure_key(prefix).is_some(), "{prefix}");
        }
    }

    #[test]
    fn shared_catalog_keys_and_placeholders_match() {
        let zh: serde_json::Value =
            serde_json::from_str(include_str!("../locales/zh-CN.json")).unwrap();
        let en: serde_json::Value =
            serde_json::from_str(include_str!("../locales/en-US.json")).unwrap();
        catalog::validate_catalogs(&[("en-US", en), ("zh-CN", zh)]).unwrap();
        assert_eq!(rust_i18n::t!("Overview", locale = "en-US"), "Devices");
        assert_eq!(rust_i18n::t!("Overview", locale = "zh-CN"), "设备");
        assert_eq!(Language::English.locale(), "en-US");
    }

    #[test]
    fn formatting_keeps_device_names_literal() {
        let name = "鼠标 🎮 %{percent}";
        assert_eq!(
            rust_i18n::t!(
                "NotificationBody",
                locale = "en-US",
                name = name,
                percent = 15
            ),
            "鼠标 🎮 %{percent} is at 15%. Charge it soon."
        );
        assert_eq!(
            rust_i18n::t!(
                "NotificationBody",
                locale = "en-US",
                percent = 15,
                name = name
            ),
            rust_i18n::t!(
                "NotificationBody",
                locale = "en-US",
                name = name,
                percent = 15
            )
        );
        assert!(
            rust_i18n::t!(
                "NotificationBody",
                locale = "zh-CN",
                name = name,
                percent = 15
            )
            .contains(name)
        );
    }
}
