//! Provider acquisition state owned by a single worker thread.
use super::*;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};

struct Apartment(bool);

impl Drop for Apartment {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: Apartment only uninitializes when its CoInitializeEx succeeded on this thread.
            unsafe {
                CoUninitialize();
            }
        }
    }
}

#[cfg(test)]
type Script = Box<dyn FnMut(&mut Sample, &AtomicU64, u64) -> Result<battery::Reading, ReadError>>;

// Field order releases device sessions/subscriptions before the COM apartment.
pub(super) struct Reader {
    pub(super) link: system::Link,
    hidpp_identity: Option<Evidence>,
    hidpp_session: Option<hidpp::Session>,
    session: Option<mchose::Session>,
    vendor_status: Option<vendor_status::Session>,
    local_hid: Option<local_hid::Session>,
    #[cfg(test)]
    script: Option<Script>,
    apartment: Apartment,
}
impl Reader {
    pub(super) fn new() -> Self {
        // SAFETY: initializes the reader thread's apartment; Apartment uninitializes once on drop.
        let apartment = Apartment(unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok());
        Self {
            session: None,
            vendor_status: None,
            local_hid: None,
            hidpp_session: None,
            hidpp_identity: None,
            link: system::Link::default(),
            #[cfg(test)]
            script: None,
            apartment,
        }
    }
    #[cfg(test)]
    pub(super) fn scripted(
        script: impl FnMut(&mut Sample, &AtomicU64, u64) -> Result<battery::Reading, ReadError>
        + 'static,
    ) -> Self {
        Self {
            session: None,
            vendor_status: None,
            local_hid: None,
            hidpp_session: None,
            hidpp_identity: None,
            link: system::Link::default(),
            script: Some(Box::new(script)),
            apartment: Apartment(false),
        }
    }
    pub(super) fn reset(&mut self) {
        self.clear_sessions();
        self.hidpp_identity = None;
        self.link = system::Link::default();
    }
    pub(super) fn clear_sessions(&mut self) {
        self.session = None;
        self.hidpp_session = None;
        self.vendor_status = None;
        self.local_hid = None;
    }

    pub(super) fn has_vendor_subscription(&self, target: &Target) -> bool {
        (matches!(target, Target::VendorStatus(_)) && self.vendor_status.is_some())
            || (matches!(target, Target::Local(t) if t.windows.is_none() && t.standard.is_none())
                && self
                    .local_hid
                    .as_ref()
                    .is_some_and(local_hid::Session::subscribed))
    }

    pub(super) fn vendor_invalid_until(&self) -> Option<std::time::Instant> {
        self.local_hid
            .as_ref()
            .and_then(local_hid::Session::invalid_until)
            .or_else(|| {
                self.vendor_status
                    .as_ref()
                    .and_then(vendor_status::Session::invalid_until)
            })
    }

    pub(super) fn status_valid_for(&self, source: Source) -> Option<Duration> {
        let subscribed = match source {
            Source::VendorHidStatus => self.vendor_status.is_some(),
            Source::LocalHid => self
                .local_hid
                .as_ref()
                .is_some_and(local_hid::Session::subscribed),
            _ => false,
        };
        subscribed.then_some(vendor_status::STATUS_VALID_FOR)
    }

    #[cfg(test)]
    pub(super) fn with_vendor_subscription(session: vendor_status::Session) -> Self {
        Self {
            vendor_status: Some(session),
            ..Self::new()
        }
    }
    #[cfg(test)]
    pub(super) fn with_local_subscription(session: vendor_status::Session) -> Self {
        Self {
            local_hid: Some(local_hid::Session::Listen(session)),
            ..Self::new()
        }
    }

    pub(super) fn read(
        &mut self,
        target: &Target,
        sample: &mut Sample,
        epoch: &AtomicU64,
        expected: u64,
        policy: &settings::ProviderPreferences,
    ) -> Result<battery::Reading, ReadError> {
        if !target.direct_reader_enabled(policy) {
            return Err(ReadError::from_status(
                Failure::Unsupported,
                "ReaderDisabled",
            ));
        }
        #[cfg(test)]
        if let Some(script) = &mut self.script {
            return script(sample, epoch, expected);
        }
        match target {
            Target::Local(t) => {
                let result = (|| {
                    if t.device.enabled(policy) {
                        if self.local_hid.is_none() {
                            let wake = self.link.wake.clone().ok_or_else(|| {
                                ReadError::new(
                                    Failure::Unsupported,
                                    "Local HID worker wake is unavailable",
                                )
                            })?;
                            self.local_hid =
                                Some(local_hid::Session::open(&t.device, epoch, expected, wake)?);
                        }
                        self.local_hid
                            .as_ref()
                            .ok_or_else(|| {
                                ReadError::new(
                                    Failure::Unsupported,
                                    "Local HID session unavailable",
                                )
                            })?
                            .observation(&t.device, epoch, expected)
                            .map(|observation| {
                                let wake = self.link.wake.clone();
                                self.link = system::Link::default();
                                self.link.wake = wake;
                                self.link.subscribed = self
                                    .local_hid
                                    .as_ref()
                                    .is_some_and(local_hid::Session::subscribed);
                                sample.source = Source::LocalHid;
                                sample.evidence_scope = crate::battery::EvidenceScope::Endpoint;
                                sample.value_observation = Some(observation.observed);
                                observation.reading
                            })
                    } else {
                        Err(ReadError::new(
                            Failure::Unsupported,
                            "Local HID profile disabled",
                        ))
                    }
                })();
                self.fallback(result, t, sample, epoch, expected, policy)
            }
            Target::VendorStatus(endpoint) => {
                if self.vendor_status.is_none() {
                    let wake = self.link.wake.clone().ok_or_else(|| {
                        ReadError::from_status(
                            Failure::Unsupported,
                            "StatusVendorHidEndpointChanged",
                        )
                    })?;
                    self.vendor_status = Some(vendor_status::Session::open(
                        endpoint, epoch, expected, wake,
                    )?);
                }
                self.link.subscribed = true;
                let observation = self
                    .vendor_status
                    .as_ref()
                    .ok_or_else(|| {
                        ReadError::from_status(
                            Failure::Unsupported,
                            "StatusVendorHidEndpointChanged",
                        )
                    })?
                    .observation()?;
                sample.value_observation = Some(observation.observed);
                Ok(observation.reading)
            }
            Target::SteelSeries(t) => {
                let result = if policy.source(Source::SteelSeries) {
                    steelseries::query(
                        &t.device,
                        epoch,
                        expected,
                        std::time::Instant::now() + Duration::from_secs(2),
                    )
                } else {
                    Err(ReadError::from_status(
                        Failure::Unsupported,
                        "ReaderDisabled",
                    ))
                };
                if result.is_ok() {
                    sample.source = Source::SteelSeries;
                    sample.evidence_scope = crate::battery::EvidenceScope::Endpoint;
                    self.link = system::Link::default();
                }
                self.fallback(result, t, sample, epoch, expected, policy)
            }
            Target::Hidpp(t) => {
                if let Some(identity) = &self.hidpp_identity {
                    sample.identity = identity.clone();
                }
                let mut result = Err(ReadError::from_status(
                    Failure::Unsupported,
                    "ReaderDisabled",
                ));
                if policy.source(Source::LogitechHidpp) {
                    result = if self.hidpp_session.is_none() {
                        match hidpp::Session::open(&t.device) {
                            Ok(session) => {
                                self.hidpp_session = Some(session);
                                Ok(())
                            }
                            Err(error) => Err(ReadError::from(error)),
                        }
                    } else {
                        Ok(())
                    }
                    .and_then(|()| {
                        self.hidpp_session
                            .as_ref()
                            .ok_or_else(|| {
                                ReadError::from_status(Failure::Unsupported, "Status052")
                            })?
                            .query(epoch, expected)
                            .map_err(ReadError::from)
                    })
                    .map(|observation| {
                        sample.source = Source::LogitechHidpp;
                        sample.evidence_scope = crate::battery::EvidenceScope::Device;
                        // A successful dedicated reader no longer needs the
                        // fallback's GATT subscriptions or health interval.
                        self.link = system::Link::default();
                        if matches!(
                            observation.identity,
                            Evidence::Unit(_) | Evidence::Strong(_)
                        ) {
                            self.hidpp_identity = Some(observation.identity.clone());
                            sample.identity = observation.identity;
                        }
                        observation.reading
                    });
                }
                #[cfg(test)]
                if t.device.is_unifying_slot() {
                    // A slot has live Unit evidence on each successful read.
                    // Do not reuse a cached Unit or a receiver-wide fallback.
                    self.hidpp_identity = None;
                    if result.is_err() {
                        sample.identity = Evidence::Unverified;
                    }
                    if result
                        .as_ref()
                        .is_err_and(|error| error.code() == Failure::Disconnected)
                    {
                        sample.connection = Some(false);
                    }
                    return result;
                }
                self.fallback(result, t, sample, epoch, expected, policy)
            }
            Target::Mchose(d) => (|| {
                if self.session.is_none() {
                    self.session = Some(mchose::Session::open(d)?);
                }
                self.session
                    .as_ref()
                    .ok_or_else(|| ReadError::from_status(Failure::Unsupported, "Status052"))?
                    .query(&mut sample.connection, epoch, expected)
            })(),
            Target::MchoseKeyboard(t) => {
                let primary_enabled = policy.keyboard_device_enabled(&t.device);
                let result = if primary_enabled {
                    mchose::query_keyboard(&t.device, epoch, expected)
                } else {
                    Err(ReadError::from_status(
                        Failure::Unsupported,
                        "ReaderDisabled",
                    ))
                };
                if result.is_ok() {
                    self.link = system::Link::default();
                    return result;
                }
                if result
                    .as_ref()
                    .is_err_and(|error| error.code() == Failure::Cancelled)
                {
                    return result;
                }
                let primary_error = result.as_ref().err().filter(|_| primary_enabled).cloned();
                let observation = (sample.source, sample.connection);
                let fallback = self.fallback(result, t, sample, epoch, expected, policy);
                if fallback
                    .as_ref()
                    .is_err_and(|error| error.code() != Failure::Cancelled)
                    && let Some(error) = primary_error
                {
                    // The primary transport's result still determines its reconnect timing.
                    (sample.source, sample.connection) = observation;
                    return Err(error);
                }
                fallback
            }
            Target::Hid(d) => d.query(epoch, expected),
            Target::Windows(d) => {
                if self.apartment.0 {
                    d.query(
                        &mut self.link,
                        system::ReadOutput {
                            source: &mut sample.source,
                            evidence_scope: &mut sample.evidence_scope,
                            connection: &mut sample.connection,
                        },
                        epoch,
                        expected,
                        policy,
                    )
                } else {
                    Err(ReadError::from_status(Failure::Unsupported, "Status077"))
                }
            }
        }
    }
    fn fallback<D>(
        &mut self,
        mut result: Result<battery::Reading, ReadError>,
        target: &super::discovery::CompositeTarget<D>,
        sample: &mut Sample,
        epoch: &AtomicU64,
        expected: u64,
        policy: &settings::ProviderPreferences,
    ) -> Result<battery::Reading, ReadError> {
        // A local mapping does not prove continuity with its standard fallback.
        // Keep the fallback's observed endpoint separate from the local route.
        let local = sample.source == Source::LocalHid;
        if result.is_err()
            && let Some(p) = &target.windows
            && self.apartment.0
        {
            result = p.query(
                &mut self.link,
                system::ReadOutput {
                    source: &mut sample.source,
                    evidence_scope: &mut sample.evidence_scope,
                    connection: &mut sample.connection,
                },
                epoch,
                expected,
                policy,
            );
            if local && result.is_ok() {
                sample.identity_endpoint = Some(p.id.clone());
                sample.identity = super::discovery::windows_identity(p);
                sample.kind = p.kind;
            }
        }
        if result.is_err()
            && policy.source(Source::HidStandard)
            && let Some(d) = &target.standard
        {
            sample.source = Source::HidStandard;
            sample.evidence_scope = crate::battery::EvidenceScope::Endpoint;
            result = d.query(epoch, expected);
            if local && result.is_ok() && d.associated {
                sample.identity_endpoint = Some(d.id.clone());
                sample.identity = super::discovery::hid_identity(d);
                sample.kind = d.kind;
            }
        }
        result
    }
}

#[cfg(test)]
mod status_lifetime_tests {
    use super::*;

    #[test]
    fn local_status_expiry_does_not_accelerate_output_queries_or_windows_fallback() {
        let mut reader = Reader::with_local_subscription(vendor_status::Session::with_test_report(
            vendor_status::Protocol::RapooVt9Pro1k,
            &[0xbb, 0xb0, 0x42, 0x40, 6, 1, 37],
        ));
        assert_eq!(
            reader.status_valid_for(Source::LocalHid),
            Some(vendor_status::STATUS_VALID_FOR)
        );
        assert_eq!(reader.status_valid_for(Source::Windows), None);
        reader.local_hid = Some(local_hid::Session::Output);
        assert_eq!(reader.status_valid_for(Source::LocalHid), None);
    }
}
