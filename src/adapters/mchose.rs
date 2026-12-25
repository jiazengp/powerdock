pub(crate) mod a7;
mod g75_usb;
pub(crate) mod keyboard;
pub(crate) mod profiles;
mod reader;
mod yjx;

use crate::{
    adapters::SourcePolicy,
    battery::Source,
    settings::{Profile, ProviderPreferences, Reader},
};
pub(crate) use reader::{Session, query_keyboard};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct MouseCapabilities {
    pub wired: bool,
    pub experimental: bool,
}

pub(crate) fn mouse_capabilities(device: &super::device::Device) -> Option<MouseCapabilities> {
    let protocol = profiles::mouse_protocol(device)?;
    Some(MouseCapabilities {
        wired: protocol.wired(),
        experimental: matches!(protocol, profiles::MouseProtocol::Yjx { .. }),
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct KeyboardCapabilities {
    pub wired: bool,
    pub sinowealth: bool,
}

pub(crate) fn keyboard_capabilities(
    device: &super::device::Device,
) -> Option<KeyboardCapabilities> {
    profiles::mchose_keyboard(device).then(|| KeyboardCapabilities {
        wired: profiles::g75_v2_wired(device),
        sinowealth: profiles::sinowealth_keyboard(device),
    })
}

const A7_PROFILE: &[Profile] = &[Profile::MchoseA7];
const YJX_PROFILE: &[Profile] = &[Profile::MchoseYjxExperimental];
const MOUSE_PROFILES: &[Profile] = &[Profile::MchoseA7, Profile::MchoseYjxExperimental];
const KEYBOARD_PROFILES: &[Profile] = &[Profile::MchoseKeyboard];
const SINOWEALTH_PROFILES: &[Profile] = &[
    Profile::MchoseKeyboard,
    Profile::MchoseSinowealthExperimental,
];

pub(crate) fn source_policy(source: Source) -> Option<SourcePolicy> {
    Some(match source {
        Source::Mchose => SourcePolicy::policy(Reader::MchoseHid, MOUSE_PROFILES, MOUSE_PROFILES),
        Source::MchoseUsb => {
            SourcePolicy::policy(Reader::MchoseUsbHid, MOUSE_PROFILES, MOUSE_PROFILES)
        }
        Source::MchoseKeyboard | Source::MchoseKeyboardUsb => SourcePolicy::policy(
            Reader::MchoseKeyboardHid,
            KEYBOARD_PROFILES,
            SINOWEALTH_PROFILES,
        ),
        _ => return None,
    })
}

pub(crate) fn mouse_device_enabled(
    device: &super::device::Device,
    policy: &ProviderPreferences,
) -> bool {
    let Some(capabilities) = mouse_capabilities(device) else {
        return false;
    };
    policy.reader(if capabilities.wired {
        Reader::MchoseUsbHid
    } else {
        Reader::MchoseHid
    }) && policy.profile(if capabilities.experimental {
        Profile::MchoseYjxExperimental
    } else {
        Profile::MchoseA7
    })
}

pub(crate) fn keyboard_device_enabled(
    device: &super::device::Device,
    policy: &ProviderPreferences,
) -> bool {
    let Some(capabilities) = keyboard_capabilities(device) else {
        return false;
    };
    policy.reader(Reader::MchoseKeyboardHid)
        && policy.profile(Profile::MchoseKeyboard)
        && (!capabilities.sinowealth || policy.profile(Profile::MchoseSinowealthExperimental))
}

pub(crate) fn mouse_assessment(device: &super::device::Device) -> Option<SourcePolicy> {
    let capabilities = mouse_capabilities(device)?;
    Some(SourcePolicy::assessed(
        if capabilities.wired {
            Reader::MchoseUsbHid
        } else {
            Reader::MchoseHid
        },
        if capabilities.experimental {
            YJX_PROFILE
        } else {
            A7_PROFILE
        },
        if capabilities.experimental {
            "mchose_yjx_experimental"
        } else {
            "mchose_mouse"
        },
    ))
}

pub(crate) fn keyboard_assessment(device: &super::device::Device) -> Option<SourcePolicy> {
    let capabilities = keyboard_capabilities(device)?;
    Some(SourcePolicy::assessed(
        Reader::MchoseKeyboardHid,
        if capabilities.sinowealth {
            SINOWEALTH_PROFILES
        } else {
            KEYBOARD_PROFILES
        },
        if capabilities.sinowealth {
            "mchose_sinowealth_experimental"
        } else if capabilities.wired {
            "mchose_keyboard_usb"
        } else {
            "mchose_keyboard"
        },
    ))
}

pub(crate) fn id(device: &super::device::Device) -> String {
    crate::battery::key(
        "mchose",
        device
            .container
            .as_deref()
            .unwrap_or(&String::from_utf16_lossy(&device.path)),
    )
}
