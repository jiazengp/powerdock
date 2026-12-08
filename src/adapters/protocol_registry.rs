//! Compiled protocol templates shared by metadata, Agent and native sessions.
use super::protocol_table::UsageMatch;
use super::{device, mchose, steelseries, vendor_status};
use crate::battery::{Failure, Kind, Power, ReadError, Reading};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "snake_case")]
#[value(rename_all = "snake_case")]
pub enum Template {
    RapooBb7,
    X23Status32,
    MchoseA7,
    SteelseriesAerox,
    SteelseriesAeroxWireless,
    SteelseriesRival,
}

#[derive(Serialize)]
pub(crate) struct TemplateDescriptor {
    pub(crate) id: Template,
    pub(crate) transport: &'static str,
    pub(crate) kind: Kind,
    pub(crate) input_bytes: &'static [u16],
    pub(crate) output_bytes: &'static [u16],
    pub(crate) report_id: u8,
    usage: UsageMatch,
    #[serde(skip_serializing_if = "Option::is_none")]
    feature_bytes: Option<u16>,
}

pub(crate) const TEMPLATES: &[TemplateDescriptor] = &[
    TemplateDescriptor {
        id: Template::RapooBb7,
        transport: "listen",
        kind: Kind::Mouse,
        input_bytes: &[7],
        output_bytes: &[],
        report_id: 0xbb,
        usage: UsageMatch::Exact {
            page: 0xff00,
            usage: 2,
        },
        feature_bytes: None,
    },
    TemplateDescriptor {
        id: Template::X23Status32,
        transport: "listen",
        kind: Kind::Mouse,
        input_bytes: &[32],
        output_bytes: &[0],
        report_id: 4,
        usage: UsageMatch::Exact {
            page: 0x000a,
            usage: 0,
        },
        feature_bytes: Some(0),
    },
    TemplateDescriptor {
        id: Template::MchoseA7,
        transport: "output_input",
        kind: Kind::Mouse,
        input_bytes: &[64],
        output_bytes: &[64],
        report_id: 0x4d,
        usage: UsageMatch::Exact {
            page: 0xff01,
            usage: 1,
        },
        feature_bytes: None,
    },
    TemplateDescriptor {
        id: Template::SteelseriesAerox,
        transport: "output_input",
        kind: Kind::Mouse,
        input_bytes: &[64, 65],
        output_bytes: &[64, 65],
        report_id: 0,
        usage: UsageMatch::VendorDefinedNonZero,
        feature_bytes: None,
    },
    TemplateDescriptor {
        id: Template::SteelseriesRival,
        transport: "output_input",
        kind: Kind::Mouse,
        input_bytes: &[64, 65],
        output_bytes: &[64, 65],
        report_id: 0,
        usage: UsageMatch::VendorDefinedNonZero,
        feature_bytes: None,
    },
    TemplateDescriptor {
        id: Template::SteelseriesAeroxWireless,
        transport: "output_input",
        kind: Kind::Mouse,
        input_bytes: &[64, 65],
        output_bytes: &[64, 65],
        report_id: 0,
        usage: UsageMatch::VendorDefinedNonZero,
        feature_bytes: None,
    },
];

impl Template {
    pub(crate) fn descriptor(self) -> &'static TemplateDescriptor {
        TEMPLATES
            .iter()
            .find(|entry| entry.id == self)
            .expect("registered template")
    }

    pub(crate) fn accepts(self, d: &device::Device) -> bool {
        let spec = self.descriptor();
        spec.input_bytes.contains(&d.input_bytes)
            && (spec.output_bytes.is_empty() || spec.output_bytes.contains(&d.output_bytes))
            && spec
                .feature_bytes
                .is_none_or(|length| length == d.feature_bytes)
            && match spec.usage {
                UsageMatch::Exact { page, usage } => d.usage_page == page && d.usage == usage,
                UsageMatch::VendorDefinedNonZero => d.usage_page >= 0xff00 && d.usage != 0,
            }
    }

    pub(crate) fn passive(self) -> Option<vendor_status::Protocol> {
        match self {
            Self::RapooBb7 => Some(vendor_status::Protocol::RapooVt9Pro1k),
            Self::X23Status32 => Some(vendor_status::Protocol::X23ProReceiver),
            _ => None,
        }
    }

    fn steelseries(self) -> Option<steelseries::Profile> {
        let (command, layout) = match self {
            Self::SteelseriesAerox => (0x92, steelseries::Layout::Aerox),
            Self::SteelseriesAeroxWireless => (0xd2, steelseries::Layout::Aerox),
            Self::SteelseriesRival => (0x92, steelseries::Layout::RivalPro),
            _ => return None,
        };
        Some(steelseries::Profile {
            name: "Local HID",
            command,
            layout,
            wired: false,
        })
    }

    pub(super) fn request(self, len: usize) -> Result<Vec<u8>, String> {
        if let Some(profile) = self.steelseries() {
            return steelseries::request(profile, len);
        }
        match self {
            Self::MchoseA7 if len == 64 => Ok(mchose::a7::request().to_vec()),
            _ => Err("unsupported: template is not an Output query".into()),
        }
    }

    pub(super) fn parse(self, bytes: &[u8]) -> Result<Option<Reading>, ReadError> {
        let reading = if let Some(profile) = self.steelseries() {
            steelseries::parse(profile, bytes)?
        } else if self == Self::MchoseA7 {
            mchose::a7::parse(bytes)
                .map_err(|error| match error {
                    mchose::a7::ParseError::Busy => ReadError::new(Failure::Busy, mchose::a7::BUSY),
                    mchose::a7::ParseError::Invalid(message) => {
                        ReadError::new(Failure::InvalidReply, message)
                    }
                })?
                .map(Into::into)
        } else {
            return Err("unsupported: template is not an Output query".into());
        };
        Ok(reading.map(|mut reading| {
            // A local protocol mapping does not verify this device's power semantics.
            reading.power = Power::Unknown;
            reading
        }))
    }
}
