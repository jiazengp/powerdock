//! Qualification, transport association, stable ordering and budget-visible discovery.
use super::*;
use std::collections::BTreeMap;

/// Discovery metadata only: admission to the read budget is not proof of connection.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Candidate {
    pub id: String,
    pub name: String,
    pub kind: Kind,
    pub sources: Vec<Source>,
    pub scheduling: &'static str,
}
pub(super) struct Discovery {
    pub(super) targets: Vec<Target>,
    pub(super) catalog: Vec<Candidate>,
    pub(super) hid_topology: Option<HidTopology>,
}

pub(super) type HidTopology = BTreeMap<String, Vec<Kind>>;

pub(super) fn hid_topology(devices: &[device::Device]) -> HidTopology {
    fn container(d: &device::Device) -> Option<&str> {
        d.container
            .as_deref()
            .filter(|c| system::peripheral_container(c))
    }
    let mut classes = BTreeMap::<&str, Vec<Kind>>::new();
    for d in devices.iter().filter(|d| d.kind() != Kind::Other) {
        if let Some(id) = container(d) {
            let kinds = classes.entry(id).or_default();
            if !kinds.contains(&d.kind()) {
                kinds.push(d.kind());
            }
        }
    }
    for kinds in classes.values_mut() {
        kinds.sort_unstable_by_key(|kind| *kind as u8);
    }
    // Standard input usages can classify a vendor collection in the same container.
    devices
        .iter()
        .filter_map(|d| {
            let kind = d.kind();
            let kinds = if kind == Kind::Other {
                classes.get(container(d)?)?.clone()
            } else {
                vec![kind]
            };
            let path = device::interface_path(&d.path);
            (!path.is_empty()).then(|| (path.to_ascii_lowercase(), kinds))
        })
        .collect()
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct CompositeTarget<D> {
    pub(super) device: D,
    pub(super) windows: Option<system::Peripheral>,
    pub(super) standard: Option<hid_standard::Device>,
}
pub(super) type HidppTarget = CompositeTarget<hidpp::Device>;
pub(super) type SteelSeriesTarget = CompositeTarget<device::Device>;

#[derive(Clone, PartialEq, Eq)]
/// Closed adapter registry; a new reader updates discovery, policy and reader dispatch.
pub(super) enum Target {
    Local(Box<CompositeTarget<local_hid::Endpoint>>),
    SteelSeries(Box<SteelSeriesTarget>),
    VendorStatus(vendor_status::Endpoint),
    Hidpp(Box<HidppTarget>),
    Hid(hid_standard::Device),
    Mchose(device::Device),
    Windows(system::Peripheral),
    MchoseKeyboard(Box<CompositeTarget<device::Device>>),
}
impl Target {
    pub(super) fn policy_changed(
        &self,
        previous: &settings::ProviderPreferences,
        next: &settings::ProviderPreferences,
    ) -> bool {
        match self {
            Self::Local(t) => {
                previous.reader(settings::Reader::LocalHid)
                    != next.reader(settings::Reader::LocalHid)
                    || previous
                        .local_profiles
                        .iter()
                        .find(|p| p.id == t.device.profile.id)
                        != next
                            .local_profiles
                            .iter()
                            .find(|p| p.id == t.device.profile.id)
                    || previous.changed_for(next, &composite_fallback_sources(t))
            }
            Self::Mchose(d) => previous.mouse_device_enabled(d) != next.mouse_device_enabled(d),
            Self::VendorStatus(endpoint) => {
                previous.vendor_status_enabled(endpoint.protocol)
                    != next.vendor_status_enabled(endpoint.protocol)
            }
            Self::MchoseKeyboard(t) => {
                previous.keyboard_device_enabled(&t.device)
                    != next.keyboard_device_enabled(&t.device)
                    || previous.changed_for(next, &composite_fallback_sources(t))
            }
            _ => previous.changed_for(next, &self.sources()),
        }
    }
    pub(super) fn direct_reader_enabled(&self, policy: &settings::ProviderPreferences) -> bool {
        match self {
            Self::Local(t) => {
                t.device.enabled(policy)
                    || composite_fallback_sources(t)
                        .iter()
                        .any(|s| policy.source(*s))
            }
            Self::MchoseKeyboard(t) => {
                policy.keyboard_device_enabled(&t.device)
                    || composite_fallback_sources(t)
                        .iter()
                        .any(|s| policy.source(*s))
            }
            Self::Mchose(d) => policy.mouse_device_enabled(d),
            Self::VendorStatus(endpoint) => policy.vendor_status_enabled(endpoint.protocol),
            Self::Hid(_) => policy.source(Source::HidStandard),
            _ => true, // Composite/Windows targets apply per-source fallback policy below.
        }
    }

    pub(super) fn sources(&self) -> Vec<Source> {
        match self {
            Self::Local(t) => composite_sources(t, Source::LocalHid),
            Self::SteelSeries(t) => composite_sources(t, Source::SteelSeries),
            Self::VendorStatus(_) => vec![Source::VendorHidStatus],
            Self::Hidpp(t) => composite_sources(t, Source::LogitechHidpp),
            Self::MchoseKeyboard(t) => composite_sources(t, mchose_keyboard_source(&t.device)),
            Self::Hid(_) => vec![Source::HidStandard],
            Self::Windows(d) => d.sources(),
            _ => vec![self.sample().source],
        }
    }
    pub(super) fn matches_interface(&self, interfaces: &[String]) -> bool {
        match self {
            Self::Local(t) => {
                device::matches_interface_path(&t.device.metadata.path, interfaces)
                    || composite_hid_changed(t, interfaces)
            }
            Self::SteelSeries(t) => {
                steelseries::matches_interface(&t.device, interfaces)
                    || composite_hid_changed(t, interfaces)
            }
            Self::Hidpp(t) => {
                t.device.matches_interface(interfaces) || composite_hid_changed(t, interfaces)
            }
            Self::Hid(d) => d.matches_interface(interfaces),
            Self::Mchose(d) => device::matches_interface_path(&d.path, interfaces),
            Self::VendorStatus(endpoint) => {
                device::matches_interface_path(&endpoint.metadata.path, interfaces)
            }
            Self::MchoseKeyboard(t) => {
                device::matches_interface_path(&t.device.path, interfaces)
                    || composite_hid_changed(t, interfaces)
            }
            Self::Windows(d) => windows_hid_changed(d, interfaces),
        }
    }
    pub(super) fn id(&self) -> String {
        match self {
            Self::Local(t) => t.device.id(),
            Self::SteelSeries(t) => steelseries::id(&t.device),
            Self::VendorStatus(endpoint) => endpoint.id(),
            Self::Hidpp(t) => t
                .windows
                .as_ref()
                .map_or_else(|| t.device.id.clone(), |p| p.id.clone()),
            Self::Hid(d) => d.id.clone(),
            Self::Mchose(d) => mchose::id(d),
            Self::MchoseKeyboard(t) => mchose::id(&t.device),
            Self::Windows(d) => d.id.clone(),
        }
    }
    pub(super) fn kind(&self) -> Kind {
        match self {
            Self::Local(t) => t.device.profile.template.descriptor().kind,
            Self::SteelSeries(_) | Self::VendorStatus(_) => Kind::Mouse,
            Self::Hidpp(t) => t.windows.as_ref().map_or(t.device.kind, |p| p.kind),
            Self::Hid(d) => d.kind,
            Self::Mchose(_) => Kind::Mouse,
            Self::MchoseKeyboard(_) => Kind::Keyboard,
            Self::Windows(d) => d.kind,
        }
    }
    pub(super) fn same_connection(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Windows(a), Self::Windows(b)) if !a.is_usb() && !b.is_usb() => {
                a.id == b.id && a.connected_hint == b.connected_hint
            }
            _ => self == other,
        }
    }
    pub(super) fn same_keyboard_interface(&self, other: &Self) -> bool {
        matches!((self, other), (Self::MchoseKeyboard(a), Self::MchoseKeyboard(b)) if a.device == b.device)
    }
    pub(super) fn sample_for(&self, policy: &settings::ProviderPreferences) -> Sample {
        let mut sample = self.sample();
        if let Self::MchoseKeyboard(target) = self
            && !policy.keyboard_device_enabled(&target.device)
            && let Some(source) = composite_fallback_sources(target)
                .into_iter()
                .find(|source| policy.source(*source))
        {
            sample.source = source;
            sample.evidence_scope = if source == Source::HidStandard {
                battery::EvidenceScope::Endpoint
            } else {
                battery::EvidenceScope::OsProfile
            };
        }
        sample
    }
    pub(super) fn sample(&self) -> Sample {
        Sample {
            connection: match self {
                Self::Mchose(d) if mchose::mouse_capabilities(d).is_some_and(|c| c.wired) => {
                    Some(true)
                }
                Self::MchoseKeyboard(t)
                    if mchose::keyboard_capabilities(&t.device).is_some_and(|c| c.wired) =>
                {
                    Some(true)
                }
                Self::Windows(d) if d.is_usb() => Some(true),
                _ => None,
            },
            id: self.id(),
            name: match self {
                Self::Local(t) => t.device.profile.name.clone(),
                Self::SteelSeries(t) => steelseries::profile(&t.device)
                    .map_or_else(|| t.device.product.clone(), |p| p.name.into()),
                Self::VendorStatus(endpoint) => endpoint.protocol.name().into(),
                Self::Hidpp(t) => t
                    .windows
                    .as_ref()
                    .map_or_else(|| t.device.name.clone(), |p| p.name.clone()),
                Self::Hid(d) => d.name.clone(),
                Self::Mchose(d) => d.product.clone(),
                Self::MchoseKeyboard(t) => t.device.product.clone(),
                Self::Windows(d) => d.name.clone(),
            },
            source: match self {
                Self::Local(_) => Source::LocalHid,
                Self::SteelSeries(_) => Source::SteelSeries,
                Self::VendorStatus(_) => Source::VendorHidStatus,
                Self::Hidpp(_) => Source::LogitechHidpp,
                Self::Hid(_) => Source::HidStandard,
                Self::Mchose(d) if mchose::mouse_capabilities(d).is_some_and(|c| c.wired) => {
                    Source::MchoseUsb
                }
                Self::Mchose(_) => Source::Mchose,
                Self::Windows(d) if !d.supports_windows_battery() => Source::HidStandard,
                Self::Windows(_) => Source::Windows,
                Self::MchoseKeyboard(t) => mchose_keyboard_source(&t.device),
            },
            evidence_scope: match self {
                Self::Local(_) | Self::SteelSeries(_) | Self::VendorStatus(_) | Self::Hid(_) => {
                    battery::EvidenceScope::Endpoint
                }
                Self::MchoseKeyboard(t)
                    if mchose::keyboard_capabilities(&t.device).is_some_and(|c| c.wired) =>
                {
                    battery::EvidenceScope::Device
                }
                Self::MchoseKeyboard(_) => battery::EvidenceScope::Receiver,
                Self::Windows(d) if !d.supports_windows_battery() => {
                    battery::EvidenceScope::Endpoint
                }
                Self::Windows(_) => battery::EvidenceScope::OsProfile,
                Self::Hidpp(_) | Self::Mchose(_) => battery::EvidenceScope::Device,
            },
            kind: self.kind(),
            at: settings::now(),
            clock: std::time::Instant::now(),
            session: 0,
            reader_epoch: 0,
            connection_epoch: 0,
            value_observation: None,
            components: Vec::new(),
            identity_endpoint: None,
            identity: match self {
                Self::Local(_) => Evidence::Route(self.id()),
                Self::SteelSeries(t) => {
                    if steelseries::profile(&t.device).is_some_and(|p| p.wired) {
                        t.device
                            .container
                            .as_ref()
                            .map_or(Evidence::Route(self.id()), |c| {
                                Evidence::Strong(battery::key("container", c))
                            })
                    } else {
                        Evidence::Route(self.id())
                    }
                }
                Self::Hidpp(t) => t
                    .windows
                    .as_ref()
                    .and_then(|p| p.container.as_ref())
                    .map_or_else(
                        || Evidence::Route(self.id()),
                        |c| Evidence::Strong(battery::key("container", c)),
                    ),
                Self::Hid(d) => hid_identity(d),
                Self::Mchose(d) if mchose::mouse_capabilities(d).is_some_and(|c| c.wired) => {
                    d.container.as_ref().map_or(Evidence::Unverified, |c| {
                        Evidence::Strong(battery::key("container", c))
                    })
                }
                Self::MchoseKeyboard(t)
                    if mchose::keyboard_capabilities(&t.device).is_some_and(|c| c.wired) =>
                {
                    t.device
                        .container
                        .as_ref()
                        .map_or(Evidence::Unverified, |c| {
                            Evidence::Strong(battery::key("container", c))
                        })
                }
                Self::Mchose(_) | Self::MchoseKeyboard(_) | Self::VendorStatus(_) => {
                    Evidence::Route(self.id())
                }
                Self::Windows(d) => windows_identity(d),
            },
            result: Err(ReadError::pending()),
        }
    }
}

pub(super) fn windows_identity(device: &system::Peripheral) -> Evidence {
    device.container.as_ref().map_or(Evidence::Unverified, |c| {
        Evidence::Strong(battery::key("container", c))
    })
}

pub(super) fn hid_identity(device: &hid_standard::Device) -> Evidence {
    if device.associated {
        device.container.as_ref().map_or(Evidence::Unverified, |c| {
            Evidence::Strong(battery::key("container", c))
        })
    } else {
        Evidence::Route(device.id.clone())
    }
}

fn mchose_keyboard_source(device: &device::Device) -> Source {
    if mchose::keyboard_capabilities(device).is_some_and(|c| c.wired) {
        Source::MchoseKeyboardUsb
    } else {
        Source::MchoseKeyboard
    }
}

fn windows_hid_changed(peripheral: &system::Peripheral, interfaces: &[String]) -> bool {
    peripheral.matches_usb_interface(interfaces)
        || peripheral
            .standard_hid
            .as_ref()
            .is_some_and(|h| h.matches_interface(interfaces))
}

fn composite_hid_changed<D>(target: &CompositeTarget<D>, interfaces: &[String]) -> bool {
    target
        .standard
        .as_ref()
        .is_some_and(|h| h.matches_interface(interfaces))
        || target
            .windows
            .as_ref()
            .is_some_and(|p| windows_hid_changed(p, interfaces))
}
pub(super) fn discover_with(
    policy: &settings::ProviderPreferences,
    watcher: Option<&crate::discovery::Watchers>,
) -> Result<Discovery, String> {
    let native_result = device::enumerate();
    let system_result = system::enumerate_with(watcher).or_else(|error| {
        if watcher.is_some() {
            crate::diagnostics::warn(
                "device_watcher_fallback",
                serde_json::json!({"error":error}),
            );
            system::enumerate()
        } else {
            Err(error)
        }
    });
    if let (Err(a), Err(b)) = (&native_result, &system_result) {
        return Err(format!("{a}；{b}"));
    }
    let hid_topology = native_result
        .as_ref()
        .ok()
        .map(|devices| hid_topology(devices));
    let hid = native_result.unwrap_or_default();
    let standard = if policy.source(Source::HidStandard) {
        hid_standard::enumerate_from(&hid)?
    } else {
        Vec::new()
    };
    let mut targets = assemble_targets(
        &hid,
        system_result.unwrap_or_default(),
        |read_windows, standard| system::enumerate_usb(&hid, read_windows, standard),
        standard,
        policy,
    );
    let catalog = prioritize_targets(&mut targets, policy);
    Ok(Discovery {
        targets,
        catalog,
        hid_topology,
    })
}

pub(super) fn assemble_targets(
    hid: &[device::Device],
    mut peripherals: Vec<system::Peripheral>,
    enumerate_usb: impl FnOnce(bool, &[hid_standard::Device]) -> Vec<system::Peripheral>,
    standard: Vec<hid_standard::Device>,
    policy: &settings::ProviderPreferences,
) -> Vec<Target> {
    let read_windows = policy.source(Source::Windows);
    if read_windows || policy.source(Source::HidStandard) {
        peripherals.extend(enumerate_usb(read_windows, &standard));
    }
    let mut targets = Vec::new();
    let mut containers = Vec::new();
    for d in hid.iter().filter(|d| policy.mouse_device_enabled(d)) {
        containers.extend(d.container.as_deref());
        targets.push(Target::Mchose(d.clone()));
    }
    let mut peripherals: Vec<_> = peripherals
        .into_iter()
        .filter(|d| {
            d.container
                .as_deref()
                .is_none_or(|c| !containers.contains(&c))
        })
        .collect();
    // A shared, OS-reported container can have both USB and Bluetooth metadata.
    // Prefer the present USB path and attach at most one qualified HID fallback.
    peripherals.sort_by_key(|d| !d.is_usb());
    let standard = if policy.source(Source::HidStandard) {
        standard
            .into_iter()
            .filter(|d| d.feature_readable())
            .filter(|d| {
                d.container
                    .as_deref()
                    .is_none_or(|c| !containers.contains(&c))
            })
            .map(|mut d| {
                d.associated = d
                    .container
                    .as_ref()
                    .is_some_and(|c| peripherals.iter().any(|p| p.container.as_ref() == Some(c)));
                if !d.associated {
                    d.id = battery::key("hid-route", &d.id);
                }
                d
            })
            .collect()
    } else {
        Vec::new()
    };
    targets.extend(peripherals.into_iter().map(Target::Windows));
    attach_standard_hid(&mut targets, standard);
    // A live USB path takes precedence over paired Bluetooth metadata for the same
    // peripheral. Keep the pairing eligible when USB is no longer present.
    let usb_containers: std::collections::HashSet<_> = targets
        .iter()
        .filter_map(|target| match target {
            Target::Windows(p) if p.is_usb() && !p.sources().is_empty() => p.container.clone(),
            _ => None,
        })
        .collect();
    targets.retain(|target| match target {
        Target::Windows(p) if p.is_usb() => !p.sources().is_empty(),
        Target::Windows(p) => p
            .container
            .as_ref()
            .is_none_or(|c| !usb_containers.contains(c)),
        _ => true,
    });
    for device in hid
        .iter()
        .filter(|d| mchose::keyboard_capabilities(d).is_some())
    {
        if !policy.keyboard_device_enabled(device)
            && !keyboard_fallback_available(&targets, device.container.as_deref(), policy)
        {
            continue;
        }
        let target = attach_composite(&mut targets, device.clone(), device.container.clone());
        targets.push(Target::MchoseKeyboard(Box::new(target)));
    }
    if policy.source(Source::LogitechHidpp) {
        attach_hidpp(&mut targets, hidpp::enumerate_from(hid).direct);
    }
    if policy.source(Source::SteelSeries) {
        attach_steelseries(&mut targets, hid.to_vec());
    }
    if policy.source(Source::VendorHidStatus) {
        targets.extend(
            vendor_status::enumerate_from(hid)
                .into_iter()
                .filter(|endpoint| policy.vendor_status_enabled(endpoint.protocol))
                .map(Target::VendorStatus),
        );
    }
    if policy.reader(settings::Reader::LocalHid) {
        for endpoint in local_hid::enumerate_from(hid, &policy.local_profiles) {
            let container = endpoint.metadata.container.clone();
            let target = attach_composite(&mut targets, endpoint, container);
            targets.push(Target::Local(Box::new(target)));
        }
    }
    targets
}

// An OS-associated Feature reader is another source of the same actor, not
// another candidate. Keep the Windows fallback and the active-device budget.
pub(super) fn attach_standard_hid(targets: &mut Vec<Target>, devices: Vec<hid_standard::Device>) {
    for hid in &devices {
        if hid.associated {
            let same = devices
                .iter()
                .filter(|d| d.associated && d.container == hid.container)
                .count();
            // Multiple collections can describe distinct batteries. Do not pick
            // one by path order or publish duplicate physical devices.
            if same != 1 {
                continue;
            }
            if let Some(Target::Windows(peripheral)) = targets.iter_mut().find(|t|
                matches!(t, Target::Windows(p) if p.container.is_some() && p.container == hid.container)) {
                peripheral.standard_hid = Some(hid.clone());
                continue;
            }
        }
        targets.push(Target::Hid(hid.clone()));
    }
}
fn composite_sources<D>(target: &CompositeTarget<D>, primary: Source) -> Vec<Source> {
    std::iter::once(primary)
        .chain(composite_fallback_sources(target))
        .collect()
}
fn composite_fallback_sources<D>(target: &CompositeTarget<D>) -> Vec<Source> {
    let mut sources = target
        .windows
        .as_ref()
        .map_or_else(Vec::new, system::Peripheral::sources);
    if target.standard.is_some() {
        sources.push(Source::HidStandard);
    }
    sources
}
fn keyboard_fallback_available(
    targets: &[Target],
    container: Option<&str>,
    policy: &settings::ProviderPreferences,
) -> bool {
    let Some(container) = container.filter(|c| system::peripheral_container(c)) else {
        return false;
    };
    targets.iter().any(|target| {
        matches!(target, Target::Windows(p) if p.container.as_deref() == Some(container)
            && p.sources().iter().any(|s| policy.source(*s)))
    }) || (policy.source(Source::HidStandard)
        && targets.iter().filter(|target| {
            matches!(target, Target::Hid(d) if d.container.as_deref() == Some(container))
        }).count() == 1)
}
fn attach_composite<D>(
    targets: &mut Vec<Target>,
    device: D,
    container_id: Option<String>,
) -> CompositeTarget<D> {
    let container_id = container_id.filter(|c| system::peripheral_container(c));
    let same_container =
        |container: &Option<String>| container_id.is_some() && *container == container_id;
    let windows = targets
        .iter()
        .position(|t| matches!(t,Target::Windows(p) if same_container(&p.container)))
        .map(|i| match targets.remove(i) {
            Target::Windows(p) => p,
            _ => unreachable!(),
        });
    let mut standards = Vec::new();
    targets.retain(|t| {
        if let Target::Hid(d) = t
            && same_container(&d.container)
        {
            standards.push(d.clone());
            return false;
        }
        true
    });
    let standard = if standards.len() == 1 {
        standards.pop()
    } else {
        None
    };
    CompositeTarget {
        device,
        windows,
        standard,
    }
}
pub(super) fn attach_hidpp(targets: &mut Vec<Target>, devices: Vec<hidpp::Device>) {
    for device in devices {
        let container = device.container.clone();
        let target = attach_composite(targets, device, container);
        targets.push(Target::Hidpp(Box::new(target)));
    }
}
pub(super) fn attach_steelseries(targets: &mut Vec<Target>, devices: Vec<device::Device>) {
    for device in steelseries::enumerate_from(&devices) {
        let container = device.container.clone();
        let target = attach_composite(targets, device, container);
        targets.push(Target::SteelSeries(Box::new(target)));
    }
}
pub(super) fn prioritize_targets(
    targets: &mut Vec<Target>,
    policy: &settings::ProviderPreferences,
) -> Vec<Candidate> {
    let candidate_sources = |target: &Target| match target {
        Target::MchoseKeyboard(t) if !policy.keyboard_device_enabled(&t.device) => {
            composite_fallback_sources(t)
        }
        _ => target.sources(),
    };
    targets.retain(|target| {
        candidate_sources(target)
            .iter()
            .any(|source| policy.source(*source))
    });
    targets.sort_by_key(|t| {
        (
            match t {
                Target::Mchose(d) if mchose::mouse_capabilities(d).is_some_and(|c| c.wired) => 0,
                Target::MchoseKeyboard(t)
                    if mchose::keyboard_capabilities(&t.device).is_some_and(|c| c.wired) =>
                {
                    0
                }
                Target::Mchose(_) => 1,
                Target::Hidpp(_) | Target::Hid(_) | Target::SteelSeries(_) => 3,
                Target::MchoseKeyboard(_) => 2,
                Target::Windows(d) if d.connected_hint => 3,
                Target::Windows(d)
                    if d.sources()
                        .iter()
                        .any(|source| *source != Source::Windows && policy.source(*source)) =>
                {
                    4
                }
                Target::VendorStatus(_) | Target::Local(_) => 4,
                Target::Windows(d) if d.kind != Kind::Other => 5,
                Target::Windows(_) => 6,
            },
            t.id(),
        )
    });
    let mut seen = std::collections::HashSet::new();
    targets.retain(|t| seen.insert(t.id()));
    let catalog = targets
        .iter()
        .enumerate()
        .map(|(index, t)| {
            let sample = t.sample();
            Candidate {
                id: sample.id,
                name: sample.name.chars().take(48).collect(),
                kind: sample.kind,
                sources: candidate_sources(t),
                scheduling: if index < battery::MAX_DEVICES {
                    "active"
                } else {
                    "budget_deferred"
                },
            }
        })
        .collect();
    if targets.len() > battery::MAX_DEVICES {
        crate::diagnostics::record(
            "budget_deferred",
            serde_json::json!({"discovered_candidates":targets.len(),"limit":battery::MAX_DEVICES}),
        );
    }
    targets.truncate(battery::MAX_DEVICES);
    catalog
}
