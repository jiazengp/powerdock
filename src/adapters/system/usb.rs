//! Windows battery properties on present USB HID peripherals.
use super::*;
use crate::adapters::device;
use crate::battery::{Failure, ReadError};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Endpoint {
    root: u32,
    paths: Vec<Vec<u16>>,
    windows_battery: bool,
}

struct Group<'a> {
    instance: String,
    nodes: BTreeSet<u32>,
    interfaces: Vec<&'a device::Device>,
}

fn parent(node: u32) -> Option<u32> {
    let mut parent = 0;
    // SAFETY: parent is a live local that receives the parent devnode.
    (unsafe { CM_Get_Parent(&mut parent, node, 0) } == CR_SUCCESS && node != parent)
        .then_some(parent)
}

fn usb_ancestry(
    start: u32,
    instance: impl Fn(u32) -> Option<String>,
    parent: impl Fn(u32) -> Option<u32>,
) -> Option<(u32, String, Vec<u32>)> {
    let mut node = start;
    let mut nodes = Vec::new();
    for _ in 0..8 {
        let id = instance(node)?.to_ascii_uppercase();
        let (device, _) = id.rsplit_once('\\')?;
        nodes.push(node);
        if device.starts_with("USB\\VID_") {
            if !device.contains("&MI_") {
                return Some((node, id, nodes));
            }
        } else if !device.starts_with("HID\\") {
            // Bluetooth HID and other buses may lead up to a USB adapter.
            return None;
        }
        node = parent(node)?;
    }
    None
}

pub(crate) fn enumerate_usb(
    interfaces: &[device::Device],
    read_windows: bool,
    standard: &[hid_standard::Device],
) -> Vec<Peripheral> {
    let mut groups = BTreeMap::new();
    for interface in interfaces {
        let Some((root, instance, nodes)) = usb_ancestry(interface.node, instance, parent) else {
            continue;
        };
        let group = groups.entry(root).or_insert_with(|| Group {
            instance,
            nodes: BTreeSet::new(),
            interfaces: Vec::new(),
        });
        group.nodes.extend(nodes);
        group.interfaces.push(interface);
    }
    groups
        .into_iter()
        .filter_map(|(root, group)| {
            let windows_battery = read_windows
                && group
                    .nodes
                    .iter()
                    .any(|node| number(*node, &BATTERY).is_some());
            if !windows_battery && standard.is_empty() {
                return None;
            }
            let container = container(root).filter(|c| peripheral_container(c));
            let has_standard = container.as_ref().is_some_and(|c| {
                standard
                    .iter()
                    .any(|d| d.container.as_ref() == Some(c) && d.feature_readable())
            });
            if !windows_battery && !has_standard {
                return None;
            }
            let mut paths: Vec<_> = group.interfaces.iter().map(|d| d.path.clone()).collect();
            paths.sort_unstable();
            let name = text(root, &DEVPKEY_Device_BusReportedDeviceDesc)
                .or_else(|| {
                    group
                        .interfaces
                        .iter()
                        .map(|d| &d.product)
                        .find(|s| !s.is_empty())
                        .cloned()
                })
                .unwrap_or_else(|| crate::i18n::text("UsbDevice"));
            Some(Peripheral {
                standard_hid: None,
                id: battery::key("usb", &group.instance),
                name,
                container,
                kind: device::common_kind(group.interfaces.into_iter()),
                connected_hint: true,
                usb: Some(Endpoint {
                    root,
                    paths,
                    windows_battery,
                }),
                nodes: group.nodes.into_iter().collect(),
                classic: None,
                low_energy: None,
            })
        })
        .collect()
}

impl Peripheral {
    #[cfg(test)]
    pub(crate) fn test_usb(container: &str, windows_battery: bool) -> Self {
        let mut peripheral = Self::test_paired(container, true);
        peripheral.id = battery::key("usb", container);
        peripheral.usb = Some(Endpoint {
            root: 0,
            paths: Vec::new(),
            windows_battery,
        });
        peripheral
    }

    pub fn is_usb(&self) -> bool {
        self.usb.is_some()
    }

    pub fn supports_windows_battery(&self) -> bool {
        self.usb.as_ref().is_none_or(|usb| usb.windows_battery)
    }

    pub fn matches_usb_interface(&self, interfaces: &[String]) -> bool {
        self.usb.as_ref().is_some_and(|usb| {
            usb.paths
                .iter()
                .any(|path| device::matches_interface_path(path, interfaces))
        })
    }

    pub(super) fn read_usb(
        &self,
        usb: &Endpoint,
        connection: &mut Option<bool>,
        policy: &crate::settings::ProviderPreferences,
    ) -> Result<Reading, ReadError> {
        let mut status = 0;
        let mut problem = 0;
        // SAFETY: status and problem are live locals written by the API.
        let present = unsafe { CM_Get_DevNode_Status(&mut status, &mut problem, usb.root, 0) }
            == CR_SUCCESS
            && status & DN_STARTED != 0;
        *connection = Some(present);
        if !present {
            return Err(ReadError::from_status(Failure::Disconnected, "Status008"));
        }
        if !usb.windows_battery || !policy.source(Source::Windows) {
            return Err(ReadError::from_status(
                Failure::Unsupported,
                "ReaderDisabled",
            ));
        }
        let (node, percent) = self
            .nodes
            .iter()
            .find_map(|&node| {
                let (kind, data) = property(node, &BATTERY)?;
                percentage(kind, &data).map(|percent| (node, percent))
            })
            .ok_or_else(|| ReadError::from_status(Failure::ReadFailed, "Status033"))?;
        let power = if number(node, &CHARGING) == Some(1) {
            Power::Charging
        } else {
            Power::Unknown
        };
        Ok(Reading::new(
            battery::Value::reported(percent),
            self.kind,
            power,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_physical_usb_device_without_crossing_another_bus() {
        for vid_pid in ["VID_1234&PID_0008", "VID_90AB&PID_4567"] {
            let nodes = [
                format!("HID\\{vid_pid}&MI_01&COL01\\collection"),
                format!("USB\\{vid_pid}&MI_01\\interface"),
                format!("USB\\{vid_pid}\\device"),
                "USB\\VID_5678&PID_0001\\hub".into(),
            ];
            let result = usb_ancestry(0, |n| nodes.get(n as usize).cloned(), |n| Some(n + 1));
            assert_eq!(
                result,
                Some((2, nodes[2].to_ascii_uppercase(), vec![0, 1, 2]))
            );
        }
        let bluetooth = [
            "HID\\DEVICE\\collection",
            "BTHLEDEVICE\\AEP\\1",
            "USB\\VID_5678&PID_0001\\adapter",
        ];
        assert!(
            usb_ancestry(
                0,
                |n| bluetooth.get(n as usize).map(|id| id.to_string()),
                |n| Some(n + 1)
            )
            .is_none()
        );
    }
}
