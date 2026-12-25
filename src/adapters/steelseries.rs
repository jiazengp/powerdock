//! Restricted direct-percent mouse protocol; experimental and read-only.
//! Profile/decoder evidence: SteelMouse d6a849bb, MIT (vendor/STEELMOUSE-MIT.txt).
use crate::{
    adapters::{
        SourcePolicy, device,
        protocol_table::{self, Fingerprint, MatchSpec, ProtocolRow, ReportLength, UsageMatch},
    },
    battery::{self, Kind, Power, Reading, Value},
    settings::{Profile as SettingsProfile, Reader},
};
mod transport;
pub(crate) use transport::query;

#[cfg(test)]
pub(crate) mod tests;

pub(crate) const SOURCE_POLICY: SourcePolicy = SourcePolicy::assessed(
    Reader::SteelseriesHid,
    &[SettingsProfile::SteelseriesDirectExperimental],
    "steelseries_direct_experimental",
);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Profile {
    pub name: &'static str,
    pub command: u8,
    pub wired: bool,
    pub(super) layout: Layout,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Layout {
    Aerox,
    RivalPro,
}

const PROTOCOLS: &[ProtocolRow<Profile>] = &[
    direct_row(
        "steelseries_aerox_1890",
        0x1890,
        3,
        Profile {
            name: "SteelSeries Aerox 3 Gen 2 Wireless",
            command: 0xd2,
            wired: false,
            layout: Layout::Aerox,
        },
    ),
    direct_row(
        "steelseries_aerox_1892",
        0x1892,
        3,
        Profile {
            name: "SteelSeries Aerox 3 Gen 2 Wireless (USB)",
            command: 0x92,
            wired: true,
            layout: Layout::Aerox,
        },
    ),
    direct_row(
        "steelseries_rival_1880",
        0x1880,
        2,
        Profile {
            name: "SteelSeries Rival Pro",
            command: 0x92,
            wired: false,
            layout: Layout::RivalPro,
        },
    ),
];

const fn direct_row(
    id: &'static str,
    pid: u16,
    interface: u8,
    profile: Profile,
) -> ProtocolRow<Profile> {
    ProtocolRow {
        id,
        fingerprint: MatchSpec {
            vendor_id: 0x1038,
            product_id: pid,
            usage: UsageMatch::VendorDefinedNonZero,
            interface: Some(interface),
            input: ReportLength::Either(64, 65),
            output: ReportLength::Either(64, 65),
            feature_bytes: None,
        },
        variant: profile,
    }
}

pub fn profile(device: &device::Device) -> Option<Profile> {
    Some(protocol_table::lookup(PROTOCOLS, device)?.ok()?.variant)
}

pub(crate) fn protocol_fingerprint(device: &device::Device) -> Option<Fingerprint> {
    protocol_table::lookup(PROTOCOLS, device).map(Fingerprint::from_lookup)
}

pub fn id(d: &device::Device) -> String {
    battery::key("steelseries-route", &String::from_utf16_lossy(&d.path))
}
pub fn matches_interface(d: &device::Device, changed: &[String]) -> bool {
    device::matches_interface_path(&d.path, changed)
}

/// Metadata only. Multiple qualifying TLCs in one route are ambiguous, not a
/// reason to query each endpoint until one responds.
pub fn enumerate_from(interfaces: &[device::Device]) -> Vec<device::Device> {
    let mut groups = std::collections::BTreeMap::<String, Vec<device::Device>>::new();
    for d in interfaces.iter().filter(|d| profile(d).is_some()) {
        let key = d
            .container
            .as_deref()
            .map_or_else(|| id(d), |c| format!("{c}:{:04x}", d.product_id));
        groups.entry(key).or_default().push(d.clone());
    }
    groups
        .into_values()
        .filter_map(|mut group| (group.len() == 1).then(|| group.remove(0)))
        .collect()
}

pub fn request(profile: Profile, length: usize) -> Result<Vec<u8>, String> {
    if !matches!(profile.command, 0x92 | 0xd2) || !matches!(length, 64 | 65) {
        return Err("unsupported: device output shape".into());
    }
    let mut request = vec![0; length];
    request[1] = profile.command; // report ID zero, then the fixed battery GET.
    Ok(request)
}

/// Native Windows report-ID-zero prefix, then the model-specific payload.
/// The selected PID decides the layout; payload zeros never select an offset.
pub fn parse(profile: Profile, frame: &[u8]) -> Result<Option<Reading>, String> {
    if !matches!(frame.len(), 64 | 65) {
        return Err("invalid_reply: device report length".into());
    }
    if frame[0] != 0 || frame[1] != profile.command {
        return Ok(None);
    }
    let raw = match profile.layout {
        Layout::Aerox => frame[2],
        Layout::RivalPro if frame[2] == 0 => frame[3],
        Layout::RivalPro => return Err("invalid_reply: device response layout".into()),
    };
    let percent = raw & 0x7f;
    // Upstream treats zero as sleep/empty, not a verified empty battery reading.
    if percent == 0 || percent > 100 {
        return Err("invalid_reply: device battery unavailable".into());
    }
    // The charging flag is not hardware-verified here. Do not infer Battery or
    // Charging and do not qualify this experimental source for notifications.
    Ok(Some(Reading::new(
        Value::reported(percent),
        Kind::Mouse,
        Power::Unknown,
    )))
}
