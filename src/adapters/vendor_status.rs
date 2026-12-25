use super::{
    SourcePolicy, device,
    protocol_table::{self, Fingerprint, MatchSpec, ProtocolRow, ReportLength, UsageMatch},
};
use crate::battery::{self, Failure, Kind, Power, Reading, Value};
use crate::settings::{Profile, ProviderPreferences, Reader};
use std::{collections::BTreeMap, time::Duration};

mod subscription;
pub(crate) use subscription::{Observation, Session};

#[cfg(test)]
mod acceptance;
#[cfg(test)]
pub(crate) mod tests;
#[cfg(test)]
mod wired_tests;
#[cfg(test)]
mod x23_rf_tests;

pub(crate) const STATUS_VALID_FOR: Duration = Duration::from_secs(12);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Protocol {
    RapooVt9Pro1k,
    X23ProReceiver,
}

const RAPOO_PROFILES: &[Profile] = &[Profile::RapooVt9Pro1kExperimental];
const X23_PROFILES: &[Profile] = &[Profile::EweadnX23ProReceiverExperimental];

pub(crate) const SOURCE_POLICY: SourcePolicy = SourcePolicy::policy(
    Reader::VendorHidStatus,
    &[
        Profile::RapooVt9Pro1kExperimental,
        Profile::EweadnX23ProReceiverExperimental,
    ],
    &[
        Profile::RapooVt9Pro1kExperimental,
        Profile::EweadnX23ProReceiverExperimental,
    ],
);

const PROTOCOLS: &[ProtocolRow<Protocol>] = &[
    ProtocolRow {
        id: "rapoo_vt9_pro_1k_185a",
        fingerprint: MatchSpec {
            output: ReportLength::Any,
            ..MatchSpec::exact(0x24ae, 0x185a, 0xff00, 2, 7, 0)
        },
        variant: Protocol::RapooVt9Pro1k,
    },
    ProtocolRow {
        id: "eweadn_x23_pro_receiver_026f",
        fingerprint: MatchSpec {
            interface: Some(1),
            feature_bytes: Some(0),
            ..MatchSpec::exact(0x04f3, 0x026f, 0x000a, 0, 32, 0)
        },
        variant: Protocol::X23ProReceiver,
    },
];

impl Protocol {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::RapooVt9Pro1k => "Rapoo VT9 Pro (1K)",
            Self::X23ProReceiver => "EWEADN X23 Pro",
        }
    }

    fn report_id(self) -> u16 {
        match self {
            Self::RapooVt9Pro1k => 0xbb,
            Self::X23ProReceiver => 0x04,
        }
    }

    fn decode(self, bytes: &[u8]) -> Result<Option<Reading>, Failure> {
        if bytes.first().copied().map(u16::from) != Some(self.report_id()) {
            return Ok(None);
        }
        let percent = match self {
            Self::RapooVt9Pro1k => match bytes {
                [0xbb, 0xb0, 0x42, 0x40, 0x06, 0x01, percent @ 1..=100] => *percent,
                _ => return Err(Failure::InvalidReply),
            },
            Self::X23ProReceiver => {
                if bytes.len() != 32 {
                    return Err(Failure::InvalidReply);
                }
                match bytes[..6] {
                    [0x04, 0, ..] => return Ok(None),
                    [0x04, 1, 1 | 2, 2, percent @ 0..=100, 0..=2] => percent,
                    _ => return Err(Failure::InvalidReply),
                }
            }
        };
        Ok(Some(Reading::new(
            Value::reported(percent),
            Kind::Mouse,
            Power::Unknown,
        )))
    }
}

pub(crate) fn profile(protocol: Protocol) -> Profile {
    match protocol {
        Protocol::RapooVt9Pro1k => Profile::RapooVt9Pro1kExperimental,
        Protocol::X23ProReceiver => Profile::EweadnX23ProReceiverExperimental,
    }
}

pub(crate) fn device_enabled(protocol: Protocol, policy: &ProviderPreferences) -> bool {
    policy.reader(Reader::VendorHidStatus) && policy.profile(profile(protocol))
}

pub(crate) fn assessment(protocol: Protocol) -> SourcePolicy {
    SourcePolicy::assessed(
        Reader::VendorHidStatus,
        match protocol {
            Protocol::RapooVt9Pro1k => RAPOO_PROFILES,
            Protocol::X23ProReceiver => X23_PROFILES,
        },
        "vendor_hid_status",
    )
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Endpoint {
    pub(crate) metadata: device::Device,
    pub(crate) protocol: Protocol,
}

impl Endpoint {
    pub(crate) fn id(&self) -> String {
        battery::key(
            "vendor-hid-status",
            &device::interface_path(&self.metadata.path).to_ascii_lowercase(),
        )
    }
}

pub(crate) fn protocol(device: &device::Device) -> Option<Protocol> {
    Some(protocol_table::lookup(PROTOCOLS, device)?.ok()?.variant)
}

pub(crate) fn protocol_fingerprint(device: &device::Device) -> Option<Fingerprint> {
    protocol_table::lookup(PROTOCOLS, device).map(Fingerprint::from_lookup)
}

pub(crate) fn receiver_container(metadata: &device::Device) -> Option<&str> {
    metadata
        .container
        .as_deref()
        .filter(|id| !id.is_empty() && super::system::peripheral_container(id))
}

pub(crate) fn enumerate_from(devices: &[device::Device]) -> Vec<Endpoint> {
    let mut groups = BTreeMap::new();
    for metadata in devices {
        let Some(protocol) = protocol(metadata) else {
            continue;
        };
        let Some(container) = receiver_container(metadata) else {
            continue;
        };
        let key = (
            metadata.vendor_id,
            metadata.product_id,
            container.to_ascii_lowercase(),
        );
        groups
            .entry(key)
            .and_modify(|entry| *entry = None)
            .or_insert_with(|| {
                Some(Endpoint {
                    metadata: metadata.clone(),
                    protocol,
                })
            });
    }
    groups.into_values().flatten().collect()
}

pub(crate) fn similar_protocols(metadata: &device::Device) -> Vec<&'static str> {
    PROTOCOLS
        .iter()
        .filter(|row| {
            (row.fingerprint.vendor_id != metadata.vendor_id
                || row.fingerprint.product_id != metadata.product_id)
                && matches!(
                    row.fingerprint.usage,
                    UsageMatch::Exact { page, usage }
                        if page >= 0xff00 && metadata.usage_page == page && metadata.usage == usage
                )
                && matches!(row.fingerprint.input, ReportLength::Exact(bytes) if bytes == metadata.input_bytes)
        })
        .map(|row| row.id)
        .collect()
}

pub(crate) fn unverified_transport(metadata: &device::Device) -> Option<&'static str> {
    match (
        metadata.vendor_id,
        metadata.product_id,
        metadata.usage_page,
        metadata.usage,
    ) {
        (0x24ae, 0x4400, 0xff00, 0x000e) => Some("rapoo_vt9_air_usb_4400"),
        (0x04f3, 0x026e, 0x000a, 0x0000) => Some("eweadn_x23_pro_usb_026e"),
        _ => None,
    }
}
