//! Data-only, instance-scoped bindings to compiled protocol templates.
use super::{device, mchose, steelseries, vendor_status};
use crate::battery::{self, Failure, ReadError};
use serde::{Deserialize, Serialize};

mod session;
pub(crate) use session::Session;
#[cfg(test)]
pub(crate) mod tests;

pub(crate) const MAX_PROFILES: usize = 16;

pub(crate) use super::protocol_registry::{TEMPLATES, Template};

pub(crate) fn interface_id(d: &device::Device) -> String {
    battery::key("hid-interface", &device::interface_path(&d.path))
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fingerprint {
    pub vendor_id: u16,
    pub product_id: u16,
    pub usage_page: u16,
    pub usage: u16,
    pub input_bytes: u16,
    pub output_bytes: u16,
    pub feature_bytes: u16,
    pub container_id: String,
}
impl Fingerprint {
    fn capture(d: &device::Device) -> Option<Self> {
        let container = vendor_status::receiver_container(d)?;
        d.path
            .strip_suffix(&[0])
            .filter(|path| !path.is_empty() && !path.contains(&0))?;
        Some(Self {
            vendor_id: d.vendor_id,
            product_id: d.product_id,
            usage_page: d.usage_page,
            usage: d.usage,
            input_bytes: d.input_bytes,
            output_bytes: d.output_bytes,
            feature_bytes: d.feature_bytes,
            container_id: battery::key("hid-container", container),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LocalProfile {
    pub id: String,
    pub name: String,
    pub interface_id: String,
    pub template: Template,
    pub fingerprint: Fingerprint,
    pub enabled: bool,
}
impl LocalProfile {
    pub(crate) fn target_id(&self) -> String {
        battery::key("local-hid", &format!("{}:{}", self.id, self.interface_id))
    }
    pub(crate) fn valid(&self) -> bool {
        valid_id(&self.id)
            && !self.name.trim().is_empty()
            && self.name.len() <= 128
            && !self.name.chars().any(char::is_control)
            && valid_hash(&self.interface_id, "hid-interface-")
            && valid_hash(&self.fingerprint.container_id, "hid-container-")
            && self.fingerprint.vendor_id != 0
            && self.fingerprint.product_id != 0
            && self.template.accepts(&self.metadata_shape())
    }
    fn metadata_shape(&self) -> device::Device {
        let f = &self.fingerprint;
        device::Device {
            path: vec![0],
            vendor_id: f.vendor_id,
            product_id: f.product_id,
            usage_page: f.usage_page,
            usage: f.usage,
            input_bytes: f.input_bytes,
            output_bytes: f.output_bytes,
            feature_bytes: f.feature_bytes,
            product: String::new(),
            node: 0,
            container: None,
        }
    }
    pub(crate) fn matches(&self, d: &device::Device) -> bool {
        self.valid()
            && self.interface_id == interface_id(d)
            && Fingerprint::capture(d).as_ref() == Some(&self.fingerprint)
    }
}

fn valid_hash(value: &str, prefix: &str) -> bool {
    value
        .strip_prefix(prefix)
        .is_some_and(|suffix| suffix.len() == 16 && suffix.bytes().all(|b| b.is_ascii_hexdigit()))
}
pub(crate) fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 48
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}
pub(crate) fn valid_profiles(profiles: &[LocalProfile]) -> bool {
    profiles.len() <= MAX_PROFILES
        && profiles.iter().enumerate().all(|(index, profile)| {
            profile.valid()
                && profiles[..index].iter().all(|other| {
                    other.id != profile.id
                        && other.interface_id != profile.interface_id
                        && other.fingerprint.container_id != profile.fingerprint.container_id
                })
        })
}

pub(crate) fn compiled(d: &device::Device) -> bool {
    mchose::profiles::mouse_protocol(d).is_some()
        || mchose::profiles::mchose_keyboard(d)
        || steelseries::profile(d).is_some()
        || vendor_status::protocol(d).is_some()
}

fn compiled_in_container(d: &device::Device, devices: &[device::Device]) -> bool {
    compiled(d)
        || vendor_status::receiver_container(d).is_some_and(|container| {
            devices.iter().any(|other| {
                compiled(other)
                    && vendor_status::receiver_container(other)
                        .is_some_and(|other| other.eq_ignore_ascii_case(container))
            })
        })
}
pub(crate) fn candidates(d: &device::Device) -> Vec<Template> {
    if compiled(d) || Fingerprint::capture(d).is_none() {
        return Vec::new();
    }
    TEMPLATES
        .iter()
        .filter(|entry| entry.id.accepts(d))
        .map(|entry| entry.id)
        .collect()
}

pub(crate) fn prepare(
    devices: &[device::Device],
    profiles: &[LocalProfile],
    interface: &str,
    template: Option<Template>,
    name: Option<String>,
    id: Option<String>,
) -> Result<LocalProfile, (&'static str, String)> {
    let matches: Vec<_> = devices
        .iter()
        .filter(|d| interface_id(d) == interface)
        .collect();
    let [device] = matches.as_slice() else {
        return Err((
            "interface_not_found",
            "Choose one current interface_id from agent compatibility".into(),
        ));
    };
    if compiled_in_container(device, devices) {
        return Err((
            "compiled_profile_exists",
            "Use the existing reader/profile controls for this interface".into(),
        ));
    }
    let candidates = candidates(device);
    let template = match template {
        Some(template) if candidates.contains(&template) => template,
        Some(_) => return Err(("template_mismatch", "The selected template does not accept this descriptor".into())),
        None => match candidates.as_slice() {
            [template] => *template,
            [] => return Err(("no_protocol_template", "No compiled template accepts this interface; a protocol implementation is required".into())),
            _ => return Err(("ambiguous_template", format!("Select an explicit template from {}", serde_json::to_string(&candidates).unwrap_or_default()))),
        },
    };
    let profile = LocalProfile {
        id: id.unwrap_or_else(|| interface.replace("hid-interface-", "local-")),
        name: name.unwrap_or_else(|| {
            if device.product.trim().is_empty() {
                "Local HID device".into()
            } else {
                device.product.clone()
            }
        }),
        interface_id: interface.into(),
        template,
        fingerprint: Fingerprint::capture(device).ok_or((
            "unqualified_interface",
            "A trusted peripheral container is required".into(),
        ))?,
        enabled: true,
    };
    let mut next: Vec<_> = profiles
        .iter()
        .filter(|p| p.id != profile.id)
        .cloned()
        .collect();
    next.push(profile.clone());
    if !valid_profiles(&next) {
        return Err(("invalid_local_profile", "Use a unique profile id, interface and container within the 16-profile limit; check the display name".into()));
    }
    Ok(profile)
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Endpoint {
    pub(crate) metadata: device::Device,
    pub(crate) profile: LocalProfile,
}
impl Endpoint {
    pub(crate) fn id(&self) -> String {
        self.profile.target_id()
    }
    pub(crate) fn enabled(&self, policy: &crate::settings::ProviderPreferences) -> bool {
        policy.reader(crate::settings::Reader::LocalHid)
            && policy
                .local_profiles
                .iter()
                .any(|p| p == &self.profile && p.enabled)
    }
    pub(crate) fn check(&self) -> Result<(), ReadError> {
        if !self.profile.enabled
            || !self.profile.matches(&self.metadata)
            || compiled(&self.metadata)
        {
            return Err(ReadError::new(
                Failure::Unsupported,
                "Local HID binding no longer qualifies",
            ));
        }
        Ok(())
    }
}
pub(crate) fn enumerate_from(
    devices: &[device::Device],
    profiles: &[LocalProfile],
) -> Vec<Endpoint> {
    if !valid_profiles(profiles) {
        return Vec::new();
    }
    profiles
        .iter()
        .filter(|p| p.enabled)
        .filter_map(|profile| {
            let matches: Vec<_> = devices
                .iter()
                .filter(|d| profile.matches(d) && !compiled_in_container(d, devices))
                .collect();
            let [metadata] = matches.as_slice() else {
                return None;
            };
            Some(Endpoint {
                metadata: (*metadata).clone(),
                profile: profile.clone(),
            })
        })
        .collect()
}
