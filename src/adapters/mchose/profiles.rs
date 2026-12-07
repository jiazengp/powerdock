//! Compiled MCHOSE protocol fingerprints.
use self::MouseProtocol::{A7, Yjx};
use crate::adapters::{
    device::Device,
    protocol_table::{self, Fingerprint, MatchSpec, ProtocolRow},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseProtocol {
    A7 { wired: bool },
    Yjx { wired: bool },
}
impl MouseProtocol {
    pub fn wired(self) -> bool {
        match self {
            Self::A7 { wired } | Self::Yjx { wired } => wired,
        }
    }
}

#[derive(Clone, Copy)]
enum KeyboardProtocol {
    Wireless,
    Sinowealth,
    G75Usb,
}

#[derive(Clone, Copy)]
enum Variant {
    Mouse(MouseProtocol),
    Keyboard(KeyboardProtocol),
}

const PROTOCOLS: &[ProtocolRow<Variant>] = &[
    mouse_row("mchose_a7_1014", 0x1014, A7 { wired: false }),
    mouse_row("mchose_a7_1018", 0x1018, A7 { wired: false }),
    mouse_row("mchose_a7_4031", 0x4031, A7 { wired: true }),
    mouse_row("mchose_yjx_418c", 0x418c, Yjx { wired: true }),
    mouse_row("mchose_yjx_4245", 0x4245, Yjx { wired: false }),
    mouse_row("mchose_yjx_4242", 0x4242, Yjx { wired: true }),
    mouse_row("mchose_yjx_4012", 0x4012, Yjx { wired: true }),
    mouse_row("mchose_yjx_4013", 0x4013, Yjx { wired: true }),
    rf_keyboard_row("mchose_keyboard_2001", 0x2001, KeyboardProtocol::Wireless),
    rf_keyboard_row("mchose_keyboard_2004", 0x2004, KeyboardProtocol::Sinowealth),
    ProtocolRow {
        id: "mchose_g75_usb_3016",
        fingerprint: MatchSpec {
            feature_bytes: Some(super::g75_usb::REPORT_BYTES as u16),
            ..MatchSpec::exact(0x3837, 0x3016, 0xff00, 1, 8, 0)
        },
        variant: Variant::Keyboard(KeyboardProtocol::G75Usb),
    },
];

const fn mouse_row(id: &'static str, pid: u16, protocol: MouseProtocol) -> ProtocolRow<Variant> {
    let (usage, bytes) = match protocol {
        A7 { .. } => (1, 64),
        Yjx { .. } => (0x10, 65),
    };
    ProtocolRow {
        id,
        fingerprint: MatchSpec::exact(0x3837, pid, 0xff01, usage, bytes, bytes),
        variant: Variant::Mouse(protocol),
    }
}

const fn rf_keyboard_row(
    id: &'static str,
    pid: u16,
    protocol: KeyboardProtocol,
) -> ProtocolRow<Variant> {
    ProtocolRow {
        id,
        fingerprint: MatchSpec::exact(0x41e4, pid, 0xff02, 2, 20, 20),
        variant: Variant::Keyboard(protocol),
    }
}

fn variant(device: &Device) -> Option<Variant> {
    Some(protocol_table::lookup(PROTOCOLS, device)?.ok()?.variant)
}

pub(crate) fn protocol_fingerprint(device: &Device) -> Option<Fingerprint> {
    protocol_table::lookup(PROTOCOLS, device).map(Fingerprint::from_lookup)
}

pub fn mchose_a7(device: &Device) -> bool {
    matches!(mouse_protocol(device), Some(A7 { .. }))
}

pub fn mouse_protocol(device: &Device) -> Option<MouseProtocol> {
    match variant(device)? {
        Variant::Mouse(protocol) => Some(protocol),
        Variant::Keyboard(_) => None,
    }
}

pub fn mouse_wired(device: &Device) -> bool {
    mouse_protocol(device).is_some_and(MouseProtocol::wired)
}

pub fn mchose_keyboard(device: &Device) -> bool {
    matches!(variant(device), Some(Variant::Keyboard(_)))
}

pub fn sinowealth_keyboard(device: &Device) -> bool {
    matches!(
        variant(device),
        Some(Variant::Keyboard(KeyboardProtocol::Sinowealth))
    )
}

pub fn g75_v2_wired(device: &Device) -> bool {
    matches!(
        variant(device),
        Some(Variant::Keyboard(KeyboardProtocol::G75Usb))
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    fn yjx(pid: u16) -> Device {
        Device {
            path: vec![],
            container: None,
            vendor_id: 0x3837,
            product_id: pid,
            product: "Renamed".into(),
            usage_page: 0xff01,
            usage: 0x10,
            input_bytes: 65,
            output_bytes: 65,
            feature_bytes: 0,
            node: 0,
        }
    }
    #[test]
    fn a7_matches_all_existing_routes_and_keeps_their_connection_mode() {
        for (pid, wired) in [(0x1014, false), (0x1018, false), (0x4031, true)] {
            let device = Device {
                usage: 1,
                input_bytes: 64,
                output_bytes: 64,
                feature_bytes: 64,
                ..yjx(pid)
            };
            assert!(mchose_a7(&device));
            assert_eq!(mouse_protocol(&device), Some(MouseProtocol::A7 { wired }));
            assert!(!mchose_keyboard(&device));
        }
    }

    #[test]
    fn exact_mouse_profiles_do_not_cross_protocol_or_native_report_layout() {
        for (pid, wired) in [
            (0x418c, true),
            (0x4245, false),
            (0x4242, true),
            (0x4012, true),
            (0x4013, true),
        ] {
            let d = yjx(pid);
            assert_eq!(mouse_protocol(&d), Some(MouseProtocol::Yjx { wired }));
        }
        for pid in [0, 0x4031, 0x418d] {
            assert!(!matches!(
                mouse_protocol(&yjx(pid)),
                Some(MouseProtocol::Yjx { .. })
            ));
        }
        let mut d = yjx(0x418c);
        d.input_bytes = 64;
        assert!(mouse_protocol(&d).is_none());
        d.input_bytes = 65;
        d.output_bytes = 64;
        assert!(mouse_protocol(&d).is_none());
        d.output_bytes = 65;
        d.usage = 1;
        assert!(mouse_protocol(&d).is_none());
        d.usage = 0x10;
        d.vendor_id = 0x41e4;
        assert!(mouse_protocol(&d).is_none());
    }
    #[test]
    fn mouse_profile_disable_is_per_device_and_rechecks_revocation() {
        use crate::{
            battery::Source,
            settings::{Profile, ProviderPreferences, Reader},
        };
        let d = yjx(0x4245);
        let original = ProviderPreferences::default();
        let mut on = original.clone();
        on.enabled_experimental
            .insert(Profile::MchoseYjxExperimental);
        assert!(on.mouse_device_enabled(&d));
        assert!(!original.mouse_device_enabled(&d));
        assert!(on.changed_for(&original, &[Source::Mchose]));
        assert!(original.source(Source::Mchose)); // A7 remains enabled: source-wide gate alone is insufficient.
        on.disabled_profiles.insert(Profile::MchoseA7);
        assert!(on.mouse_device_enabled(&d)); // A7 is not a parent switch for another protocol.
        let mut a7 = yjx(0x1018);
        a7.usage = 1;
        a7.input_bytes = 64;
        a7.output_bytes = 64;
        assert!(!on.mouse_device_enabled(&a7));
        assert!(original.mouse_device_enabled(&a7));
        on.disabled_readers.insert(Reader::MchoseHid);
        assert!(!on.mouse_device_enabled(&d));
        assert!(Profile::experimental_variants().contains(&Profile::MchoseYjxExperimental));
        assert!(!Profile::experimental_variants().contains(&Profile::MchoseA7));
    }
    #[test]
    fn keyboard_fingerprint_is_model_and_collection_scoped() {
        let mut d = Device {
            path: vec![],
            container: None,
            vendor_id: 0x41e4,
            product_id: 0x2004,
            product: "Renamed keyboard".into(),
            usage_page: 0xff02,
            usage: 2,
            input_bytes: 20,
            output_bytes: 20,
            feature_bytes: 0,
            node: 0,
        };
        assert!(sinowealth_keyboard(&d));
        d.product_id = 0x2203; // Wired uses a different Feature transport.
        assert!(!mchose_keyboard(&d));
        d.product_id = 0x2004;
        d.usage_page = 1;
        assert!(!mchose_keyboard(&d));
    }
    #[test]
    fn wired_g75_only_matches_its_battery_collection() {
        let mut d = yjx(0x3016);
        d.usage_page = 0xff00;
        d.usage = 1;
        d.input_bytes = 8;
        d.output_bytes = 0;
        d.feature_bytes = 520;
        assert!(g75_v2_wired(&d));
        assert!(crate::settings::ProviderPreferences::default().keyboard_device_enabled(&d));
        d.feature_bytes = 6;
        assert!(!mchose_keyboard(&d));
        d.feature_bytes = 520;
        d.product_id = 0x2021;
        assert!(!mchose_keyboard(&d));
    }
    #[test]
    fn opt_in_and_disable_revoke_only_the_new_keyboard_profile() {
        use crate::{
            battery::Source,
            settings::{Profile, ProviderPreferences, Reader},
        };
        let mut d = Device {
            path: vec![],
            container: None,
            vendor_id: 0x41e4,
            product_id: 0x2004,
            product: "Any display name".into(),
            usage_page: 0xff02,
            usage: 2,
            input_bytes: 20,
            output_bytes: 20,
            feature_bytes: 0,
            node: 0,
        };
        let original = ProviderPreferences::default();
        assert!(!original.keyboard_device_enabled(&d));
        let mut opted = original.clone();
        opted
            .enabled_experimental
            .insert(Profile::MchoseSinowealthExperimental);
        assert!(opted.keyboard_device_enabled(&d));
        assert!(original.changed_for(&opted, &[Source::MchoseKeyboard]));
        assert!(!original.changed_for(&opted, &[Source::Windows]));
        let mut disabled = opted.clone();
        disabled.disabled_readers.insert(Reader::MchoseKeyboardHid);
        assert!(!disabled.keyboard_device_enabled(&d));
        disabled = opted.clone();
        disabled
            .disabled_profiles
            .insert(Profile::MchoseSinowealthExperimental);
        assert!(!disabled.keyboard_device_enabled(&d));
        assert!(opted.changed_for(&disabled, &[Source::MchoseKeyboard]));
        d.product_id = 0x2001;
        assert!(original.keyboard_device_enabled(&d));
        assert!(disabled.keyboard_device_enabled(&d));
    }
}
