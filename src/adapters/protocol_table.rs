#![forbid(unsafe_code)]

use super::device::Device;
use serde::Serialize;

pub(super) struct ProtocolRow<Variant> {
    pub(super) id: &'static str,
    pub(super) fingerprint: MatchSpec,
    pub(super) variant: Variant,
}

#[derive(Clone, Copy, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(super) enum UsageMatch {
    Exact { page: u16, usage: u16 },
    VendorDefinedNonZero,
}

impl UsageMatch {
    fn rejection(self, device: &Device) -> Option<Reason> {
        match self {
            Self::Exact { page, usage: _ } if device.usage_page != page => {
                Some(Reason::UsagePageMismatch)
            }
            Self::VendorDefinedNonZero if device.usage_page < 0xff00 => {
                Some(Reason::UsagePageMismatch)
            }
            Self::Exact { usage, .. } if device.usage != usage => Some(Reason::UsageMismatch),
            Self::VendorDefinedNonZero if device.usage == 0 => Some(Reason::UsageMismatch),
            _ => None,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum ReportLength {
    Any,
    Exact(u16),
    Either(u16, u16),
}

impl ReportLength {
    fn accepts(self, bytes: u16) -> bool {
        match self {
            Self::Any => true,
            Self::Exact(expected) => bytes == expected,
            Self::Either(first, second) => bytes == first || bytes == second,
        }
    }

    fn from_slices(lengths: &[u16]) -> Self {
        match lengths {
            [] => Self::Any,
            [length] => Self::Exact(*length),
            [first, second] => Self::Either(*first, *second),
            _ => panic!("protocol length list has more than two entries"),
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct DescriptorMatch {
    usage: UsageMatch,
    input: ReportLength,
    output: ReportLength,
    feature_bytes: Option<u16>,
}

impl DescriptorMatch {
    pub(super) fn from_slices(
        usage: UsageMatch,
        input: &[u16],
        output: &[u16],
        feature_bytes: Option<u16>,
    ) -> Self {
        Self {
            usage,
            input: ReportLength::from_slices(input),
            output: ReportLength::from_slices(output),
            feature_bytes,
        }
    }

    fn rejection(&self, device: &Device) -> Option<Reason> {
        self.usage
            .rejection(device)
            .or_else(|| self.shape_rejection(device))
    }

    fn shape_rejection(&self, device: &Device) -> Option<Reason> {
        if !self.input.accepts(device.input_bytes) {
            Some(Reason::InputLengthMismatch)
        } else if !self.output.accepts(device.output_bytes) {
            Some(Reason::OutputLengthMismatch)
        } else if self
            .feature_bytes
            .is_some_and(|expected| device.feature_bytes != expected)
        {
            Some(Reason::FeatureLengthMismatch)
        } else {
            None
        }
    }

    pub(super) fn accepts(&self, device: &Device) -> bool {
        self.rejection(device).is_none()
    }
}

pub(super) struct MatchSpec {
    pub(super) vendor_id: u16,
    pub(super) product_id: u16,
    pub(super) usage: UsageMatch,
    pub(super) interface: Option<u8>,
    pub(super) input: ReportLength,
    pub(super) output: ReportLength,
    pub(super) feature_bytes: Option<u16>,
}

impl MatchSpec {
    pub(super) const fn exact(
        vendor_id: u16,
        product_id: u16,
        page: u16,
        usage: u16,
        input_bytes: u16,
        output_bytes: u16,
    ) -> Self {
        Self {
            vendor_id,
            product_id,
            usage: UsageMatch::Exact { page, usage },
            interface: None,
            input: ReportLength::Exact(input_bytes),
            output: ReportLength::Exact(output_bytes),
            feature_bytes: None,
        }
    }

    fn rejection(&self, device: &Device) -> Option<Reason> {
        self.usage.rejection(device).or_else(|| {
            self.interface
                .is_some_and(|interface| !matches_interface(&device.path, interface))
                .then_some(Reason::InterfaceMismatch)
                .or_else(|| {
                    DescriptorMatch {
                        usage: self.usage,
                        input: self.input,
                        output: self.output,
                        feature_bytes: self.feature_bytes,
                    }
                    .shape_rejection(device)
                })
        })
    }
}

fn matches_interface(path: &[u16], interface: u8) -> bool {
    let Some(path) = path.strip_suffix(&[0]) else {
        return false;
    };
    if path.contains(&0) {
        return false;
    }
    let path = String::from_utf16_lossy(path).to_ascii_lowercase();
    let expected = format!("{interface:02x}");
    let mut interfaces = path
        .split(['#', '&'])
        .filter_map(|part| part.strip_prefix("mi_"));
    interfaces.next() == Some(expected.as_str()) && interfaces.next().is_none()
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum Reason {
    Matched,
    PidMismatch,
    UsagePageMismatch,
    UsageMismatch,
    InterfaceMismatch,
    InputLengthMismatch,
    OutputLengthMismatch,
    FeatureLengthMismatch,
    DescriptorMismatch,
    AmbiguousRows,
}

#[derive(Serialize)]
pub(crate) struct Fingerprint {
    #[serde(skip_serializing_if = "Option::is_none")]
    row_id: Option<&'static str>,
    reason: Reason,
}

impl Fingerprint {
    pub(super) fn from_lookup<Variant>(result: Result<&ProtocolRow<Variant>, Self>) -> Self {
        match result {
            Ok(row) => Self {
                row_id: Some(row.id),
                reason: Reason::Matched,
            },
            Err(rejected) => rejected,
        }
    }
}

pub(super) fn lookup<'rows, Variant>(
    rows: &'rows [ProtocolRow<Variant>],
    device: &Device,
) -> Option<Result<&'rows ProtocolRow<Variant>, Fingerprint>> {
    let mut matched = None;
    let mut rejected = None;
    let mut known_vendor = false;
    for row in rows
        .iter()
        .filter(|row| row.fingerprint.vendor_id == device.vendor_id)
    {
        known_vendor = true;
        if row.fingerprint.product_id != device.product_id {
            continue;
        }
        if let Some(reason) = row.fingerprint.rejection(device) {
            rejected = Some(if rejected.is_some() {
                Fingerprint {
                    row_id: None,
                    reason: Reason::DescriptorMismatch,
                }
            } else {
                Fingerprint {
                    row_id: Some(row.id),
                    reason,
                }
            });
        } else if matched.replace(row).is_some() {
            return Some(Err(Fingerprint {
                row_id: None,
                reason: Reason::AmbiguousRows,
            }));
        }
    }
    if let Some(row) = matched {
        Some(Ok(row))
    } else {
        known_vendor.then_some(Err(rejected.unwrap_or(Fingerprint {
            row_id: None,
            reason: Reason::PidMismatch,
        })))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlapping_rows_must_not_select_the_first_match() {
        let device = Device {
            path: Vec::new(),
            node: 0,
            container: None,
            vendor_id: 0x1234,
            product_id: 0xabcd,
            product: String::new(),
            usage_page: 0xff00,
            usage: 1,
            input_bytes: 64,
            output_bytes: 64,
            feature_bytes: 0,
        };
        let rows = [
            ProtocolRow {
                id: "one",
                fingerprint: MatchSpec::exact(0x1234, 0xabcd, 0xff00, 1, 64, 64),
                variant: (),
            },
            ProtocolRow {
                id: "two",
                fingerprint: MatchSpec::exact(0x1234, 0xabcd, 0xff00, 1, 64, 64),
                variant: (),
            },
        ];
        assert!(matches!(
            lookup(&rows, &device),
            Some(Err(Fingerprint {
                row_id: None,
                reason: Reason::AmbiguousRows,
            }))
        ));
    }
}
