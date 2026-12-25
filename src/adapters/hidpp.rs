//! Read-only HID++ provider backed by the pinned OpenLogi protocol crate.
//!
//! Receiver routes are discoverable for diagnostics but intentionally ineligible
//! for automatic monitoring until pairing replacement has hardware evidence.
mod features;
mod session;
mod transport;
pub use session::Session;

use crate::{
    adapters::{SourcePolicy, device},
    battery::{self, Kind, Reading},
    identity::Evidence,
    settings::{Profile, Reader},
};
use std::{collections::BTreeMap, fmt, sync::Arc};

pub const RECEIVER_PAUSED: &str = "unsupported: wireless receiver slots require verified pairing-replacement identity; automatic monitoring is paused";

pub(crate) const SOURCE_POLICY: SourcePolicy = SourcePolicy::assessed(
    Reader::LogitechHidpp,
    &[Profile::LogitechHidppExperimental],
    "logitech_hidpp_experimental",
);

#[derive(Clone, PartialEq, Eq)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub container: Option<String>,
    pub kind: Kind,
    route: Arc<CollectionGroup>,
    #[cfg(test)]
    slot: Option<tests::unifying::SlotBinding>,
}

#[derive(PartialEq, Eq)]
struct CollectionGroup {
    key: String,
    endpoints: Vec<device::Device>,
}

impl CollectionGroup {
    fn matches_interface(&self, interfaces: &[String]) -> bool {
        self.endpoints
            .iter()
            .any(|d| device::matches_interface_path(&d.path, interfaces))
    }
}

/// A receiver is a set of HID collections. Paired peripherals require live
/// evidence before they can become separate monitoring targets.
pub(crate) struct Receiver {
    route: Arc<CollectionGroup>,
}

impl Receiver {
    pub(crate) fn unifying_inventory_candidate(&self) -> bool {
        matches!(self.route.endpoints.as_slice(), [short, long]
            if short.product_id == 0xc52b
                && long.product_id == 0xc52b
                && short.usage == 1
                && long.usage == 2
                && short.container == long.container
                && short.container.as_deref().is_some_and(|id| !id.is_empty() && super::system::peripheral_container(id)))
    }

    pub(crate) fn matches_interface(&self, interfaces: &[String]) -> bool {
        self.route.matches_interface(interfaces)
    }
}

#[derive(Default)]
pub(crate) struct Inventory {
    pub(crate) direct: Vec<Device>,
    pub(crate) receivers: Vec<Receiver>,
}

const DIRECT_INDEX: u8 = 0xff;

impl fmt::Debug for Device {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HidppDevice").field("id", &self.id).finish()
    }
}
impl Device {
    pub fn gate_key(&self) -> String {
        self.route.key.clone()
    }
    pub fn matches_interface(&self, interfaces: &[String]) -> bool {
        self.route.matches_interface(interfaces)
    }

    #[cfg(test)]
    pub(crate) fn is_unifying_slot(&self) -> bool {
        self.slot.is_some()
    }
}
pub(crate) fn eligible_collection(d: &device::Device) -> bool {
    d.vendor_id == openlogi_device_registry::LOGITECH_VENDOR_ID
        && d.usage_page == 0xff00
        && matches!(
            (d.usage, d.input_bytes, d.output_bytes),
            (1, 7, 7) | (2, 20, 20)
        )
}
/// Metadata only: no device opens, ping, register reads, or output reports.
pub(crate) fn enumerate_from(interfaces: &[device::Device]) -> Inventory {
    let mut groups: BTreeMap<String, Vec<device::Device>> = BTreeMap::new();
    for d in interfaces.iter().filter(|d| eligible_collection(d)) {
        let route = d
            .container
            .clone()
            .unwrap_or_else(|| String::from_utf16_lossy(&d.path));
        let key = battery::key("hidpp-gate", &format!("{}:{:04x}", route, d.product_id));
        groups.entry(key).or_default().push(d.clone());
    }
    let mut inventory = Inventory::default();
    for (group, mut endpoints) in groups {
        endpoints.sort_by(|a, b| a.usage.cmp(&b.usage).then_with(|| a.path.cmp(&b.path)));
        if endpoints.len() > 2
            || endpoints
                .windows(2)
                .any(|pair| pair[0].usage == pair[1].usage)
        {
            continue;
        }
        let first = &endpoints[0];
        if openlogi_device_registry::receiver::find_receiver(first.vendor_id, first.product_id)
            .is_some()
        {
            inventory.receivers.push(Receiver {
                route: Arc::new(CollectionGroup {
                    key: group,
                    endpoints,
                }),
            });
            continue;
        }
        inventory.direct.push(Device {
            id: route_id(&group, DIRECT_INDEX),
            name: first.product.chars().take(64).collect(),
            container: first.container.clone(),
            kind: Kind::Other,
            #[cfg(test)]
            slot: None,
            route: Arc::new(CollectionGroup {
                key: group,
                endpoints,
            }),
        });
    }
    inventory
}

fn route_id(group: &str, index: u8) -> String {
    battery::key("hidpp-route", &format!("{group}:{index}"))
}

pub struct Observation {
    pub reading: Reading,
    pub identity: Evidence,
}
#[cfg(test)]
mod tests;
