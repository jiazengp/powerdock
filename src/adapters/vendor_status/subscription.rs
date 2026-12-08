use super::{Endpoint, Protocol, STATUS_VALID_FOR, protocol, receiver_container};
use crate::{
    adapters::{
        device::feature::{OpenDevice, check_session, error},
        gatt::Wake,
    },
    battery::{Failure, ReadError, Reading},
};
use std::{
    sync::{Arc, Mutex, atomic::AtomicU64},
    time::{Duration, Instant},
};
use windows::{
    Devices::HumanInterfaceDevice::{HidDevice, HidInputReportReceivedEventArgs},
    Foundation::TypedEventHandler,
    Storage::{FileAccessMode, Streams::DataReader},
};

#[derive(Clone)]
pub(crate) struct Observation {
    pub(crate) reading: Reading,
    pub(crate) observed: (u64, Instant),
}

#[derive(Default)]
struct Inbox {
    retired: bool,
    latest: Option<Observation>,
    invalid_at: Option<Instant>,
    #[cfg(test)]
    first_since: Option<Instant>,
    #[cfg(test)]
    first: Option<Observation>,
}

impl Inbox {
    fn accept(&mut self, protocol: Protocol, bytes: &[u8], observed: (u64, Instant)) -> bool {
        if self.retired
            || self
                .latest
                .as_ref()
                .is_some_and(|last| last.observed.1 >= observed.1)
        {
            return false;
        }
        let reading = match protocol.decode(bytes) {
            Ok(Some(reading)) => reading,
            Ok(None) => return false,
            Err(_) => return self.note_invalid(observed.1),
        };
        let observation = Observation { reading, observed };
        #[cfg(test)]
        if self.first.is_none() && self.first_since.is_some_and(|start| observed.1 >= start) {
            self.first = Some(observation.clone());
        }
        self.latest = Some(observation);
        if self.invalid_at.is_some_and(|invalid| invalid <= observed.1) {
            self.invalid_at = None;
        }
        true
    }

    fn fresh_observation(&self, now: Instant) -> Option<&Observation> {
        self.latest
            .as_ref()
            .filter(|latest| now.saturating_duration_since(latest.observed.1) < STATUS_VALID_FOR)
    }

    fn note_invalid(&mut self, at: Instant) -> bool {
        if self.retired
            || self
                .latest
                .as_ref()
                .is_some_and(|last| last.observed.1 >= at)
            || self.invalid_at.is_some_and(|last| last >= at)
        {
            return false;
        }
        let new_failure = !self.has_recent_invalid(at) && self.fresh_observation(at).is_none();
        self.invalid_at = Some(at);
        new_failure
    }

    fn has_recent_invalid(&self, now: Instant) -> bool {
        self.invalid_until().is_some_and(|deadline| now < deadline)
    }

    fn invalid_until(&self) -> Option<Instant> {
        self.invalid_at.map(|at| at + STATUS_VALID_FOR)
    }

    fn observation(&self, now: Instant) -> Result<Observation, ReadError> {
        if self.retired {
            return Err(unavailable());
        }
        if let Some(latest) = self.fresh_observation(now) {
            return Ok(latest.clone());
        }
        if self.has_recent_invalid(now) {
            return Err(ReadError::from_status(
                Failure::InvalidReply,
                "StatusVendorHidInvalidReport",
            ));
        }
        Err(ReadError::from_status(
            Failure::SleepSuspected,
            "StatusVendorHidWaiting",
        ))
    }

    fn retire(&mut self) -> bool {
        let was_active = !self.retired;
        self.retired = true;
        self.latest = None;
        self.invalid_at = None;
        was_active
    }
}

fn unavailable() -> ReadError {
    ReadError::from_status(Failure::ReadFailed, "StatusVendorHidEndpointChanged")
}

struct Subscription {
    device: OpenDevice,
    token: i64,
}

impl Drop for Subscription {
    fn drop(&mut self) {
        let _ = self.device.0.RemoveInputReportReceived(self.token);
    }
}

pub(crate) struct Session {
    inbox: Arc<Mutex<Inbox>>,
    _subscription: Option<Subscription>,
}

impl Drop for Session {
    fn drop(&mut self) {
        if let Ok(mut inbox) = self.inbox.lock() {
            inbox.retire();
        }
    }
}

impl Session {
    pub(crate) fn open_local(
        metadata: &crate::adapters::device::Device,
        protocol: Protocol,
        generation: &AtomicU64,
        expected: u64,
        wake: Wake,
    ) -> Result<Self, ReadError> {
        let template = match protocol {
            Protocol::RapooVt9Pro1k => crate::adapters::local_hid::Template::RapooBb7,
            Protocol::X23ProReceiver => crate::adapters::local_hid::Template::X23Status32,
        };
        if !template.accepts(metadata) {
            return Err(unavailable());
        }
        Self::subscribe(
            metadata,
            protocol,
            generation,
            expected,
            Instant::now() + Duration::from_secs(2),
            wake,
            Inbox::default(),
        )
    }

    pub(crate) fn open(
        endpoint: &Endpoint,
        generation: &AtomicU64,
        expected: u64,
        wake: Wake,
    ) -> Result<Self, ReadError> {
        Self::open_receiver(endpoint, generation, expected, wake, Inbox::default())
    }

    fn open_receiver(
        endpoint: &Endpoint,
        generation: &AtomicU64,
        expected: u64,
        wake: Wake,
        inbox: Inbox,
    ) -> Result<Self, ReadError> {
        let deadline = Instant::now() + Duration::from_secs(2);
        check_session(generation, expected, deadline)?;
        let metadata = &endpoint.metadata;
        let selected = endpoint.protocol;
        if protocol(metadata) != Some(selected) {
            return Err(ReadError::from_status(
                Failure::Unsupported,
                "StatusVendorHidEndpointChanged",
            ));
        }
        Self::subscribe(
            metadata, selected, generation, expected, deadline, wake, inbox,
        )
    }

    #[cfg(test)]
    pub(super) fn open_rf_for_acceptance(
        endpoint: &Endpoint,
        generation: &AtomicU64,
        started: Instant,
        wake: Wake,
    ) -> Result<Self, ReadError> {
        Self::open_receiver(
            endpoint,
            generation,
            1,
            wake,
            Inbox {
                first_since: Some(started),
                ..Inbox::default()
            },
        )
    }

    fn subscribe(
        metadata: &crate::adapters::device::Device,
        selected: Protocol,
        generation: &AtomicU64,
        expected: u64,
        deadline: Instant,
        wake: Wake,
        inbox: Inbox,
    ) -> Result<Self, ReadError> {
        let unsupported =
            || ReadError::from_status(Failure::Unsupported, "StatusVendorHidEndpointChanged");
        if receiver_container(metadata).is_none()
            || !metadata
                .path
                .strip_suffix(&[0])
                .is_some_and(|path| !path.is_empty() && !path.contains(&0))
        {
            return Err(unsupported());
        }
        let device = OpenDevice::open(
            &metadata.path,
            FileAccessMode::Read,
            deadline,
            generation,
            expected,
        )?;
        if device.0.VendorId().map_err(error)? != metadata.vendor_id
            || device.0.ProductId().map_err(error)? != metadata.product_id
            || device.0.UsagePage().map_err(error)? != metadata.usage_page
            || device.0.UsageId().map_err(error)? != metadata.usage
        {
            return Err(unsupported());
        }
        check_session(generation, expected, deadline)?;
        let expected_bytes = usize::from(metadata.input_bytes);
        let inbox = Arc::new(Mutex::new(inbox));
        let callback_inbox = inbox.clone();
        let token = device
            .0
            .InputReportReceived(&TypedEventHandler::<
                HidDevice,
                HidInputReportReceivedEventArgs,
            >::new(move |_, args| {
                let Some(args) = args.as_ref() else {
                    return Ok(());
                };
                let observed = (crate::settings::now(), Instant::now());
                let changed = capture(args, selected, expected_bytes, &callback_inbox, observed)
                    .unwrap_or_else(|_| {
                        callback_inbox.lock().is_ok_and(|mut inbox| inbox.retire())
                    });
                if changed {
                    wake();
                }
                Ok(())
            }))
            .map_err(error)?;
        let session = Self {
            inbox,
            _subscription: Some(Subscription { device, token }),
        };
        check_session(generation, expected, deadline)?;
        Ok(session)
    }

    #[cfg(test)]
    pub(super) fn open_x23_usb_for_acceptance(
        metadata: &crate::adapters::device::Device,
        generation: &AtomicU64,
        started: Instant,
        wake: Wake,
    ) -> Result<Self, ReadError> {
        if super::unverified_transport(metadata) != Some("eweadn_x23_pro_usb_026e")
            || metadata.input_bytes != 32
        {
            return Err(ReadError::from_status(
                Failure::Unsupported,
                "StatusVendorHidEndpointChanged",
            ));
        }
        Self::subscribe(
            metadata,
            Protocol::X23ProReceiver,
            generation,
            1,
            started + Duration::from_secs(2),
            wake,
            Inbox {
                first_since: Some(started),
                ..Inbox::default()
            },
        )
    }

    #[cfg(test)]
    pub(super) fn get_x23_usb_feature_for_acceptance(
        &self,
        generation: &AtomicU64,
    ) -> Result<Instant, ReadError> {
        let started = self.arm_first_report()?;
        super::acceptance::read_x23_feature(
            &self._subscription.as_ref().ok_or_else(unavailable)?.device,
            started + Duration::from_secs(2),
            generation,
        )
    }

    #[cfg(test)]
    pub(super) fn arm_first_report(&self) -> Result<Instant, ReadError> {
        let mut inbox = self.inbox.lock().map_err(|_| unavailable())?;
        if inbox.retired {
            return Err(unavailable());
        }
        let started = Instant::now();
        inbox.first_since = Some(started);
        inbox.first = None;
        Ok(started)
    }

    #[cfg(test)]
    pub(super) fn first_report_for_acceptance(&self) -> Result<Option<Observation>, ReadError> {
        let inbox = self.inbox.lock().map_err(|_| unavailable())?;
        if inbox.retired {
            return Err(unavailable());
        }
        Ok(inbox.first.clone())
    }

    #[cfg(test)]
    pub(super) fn wait_for_first_report(
        &self,
        events: &std::sync::mpsc::Receiver<()>,
        started: Instant,
        timeout: Duration,
    ) -> Result<Observation, ReadError> {
        use std::sync::mpsc::RecvTimeoutError;

        let deadline = started + timeout;
        loop {
            if let Some(report) = self.first_report_for_acceptance()? {
                if report.observed.1 < started {
                    return Err(ReadError::new(
                        Failure::InvalidReply,
                        "A battery report arrived before the observation window opened",
                    ));
                }
                if report.observed.1 < deadline {
                    return Ok(report);
                }
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(ReadError::new(
                    Failure::Timeout,
                    format!(
                        "No accepted battery report within {} ms",
                        timeout.as_millis()
                    ),
                ));
            }
            if events.recv_timeout(remaining) == Err(RecvTimeoutError::Disconnected) {
                return Err(ReadError::new(
                    Failure::Disconnected,
                    "Status report listener closed",
                ));
            }
        }
    }

    pub(crate) fn observation(&self) -> Result<Observation, ReadError> {
        self.inbox
            .lock()
            .map_err(|_| unavailable())?
            .observation(Instant::now())
    }

    pub(crate) fn invalid_until(&self) -> Option<Instant> {
        self.inbox.lock().ok()?.invalid_until()
    }

    #[cfg(test)]
    pub(crate) fn with_test_report(protocol: Protocol, bytes: &[u8]) -> Self {
        Self::with_test_report_at(protocol, bytes, Instant::now())
    }

    #[cfg(test)]
    pub(crate) fn with_test_report_at(protocol: Protocol, bytes: &[u8], at: Instant) -> Self {
        let mut inbox = Inbox::default();
        assert!(inbox.accept(protocol, bytes, (crate::settings::now(), at)));
        Self {
            inbox: Arc::new(Mutex::new(inbox)),
            _subscription: None,
        }
    }
}

fn capture(
    args: &HidInputReportReceivedEventArgs,
    protocol: Protocol,
    expected_bytes: usize,
    inbox: &Mutex<Inbox>,
    observed: (u64, Instant),
) -> windows::core::Result<bool> {
    let report = args.Report()?;
    if report.Id()? != protocol.report_id() {
        return Ok(false);
    }
    let buffer = report.Data()?;
    if buffer.Length()? as usize != expected_bytes {
        return Ok(inbox
            .lock()
            .is_ok_and(|mut inbox| inbox.note_invalid(observed.1)));
    }
    let mut storage = [0; 32];
    let Some(bytes) = storage.get_mut(..expected_bytes) else {
        return Ok(false);
    };
    let reader = DataReader::FromBuffer(&buffer)?;
    let result = reader.ReadBytes(bytes);
    let _ = reader.Close();
    result?;
    Ok(inbox
        .lock()
        .is_ok_and(|mut inbox| inbox.accept(protocol, bytes, observed)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rf_acceptance_wait_ignores_bad_reports_and_preserves_the_first_valid_packet() {
        let started = Instant::now() - Duration::from_millis(4);
        let protocol = Protocol::RapooVt9Pro1k;
        let (wake, events) = std::sync::mpsc::channel();
        let mut inbox = Inbox {
            first_since: Some(started),
            ..Inbox::default()
        };
        let mut bytes = [0xbb, 0xb0, 0x42, 0x40, 0x06, 1, 255];
        assert!(inbox.accept(protocol, &bytes, (1, started)));
        assert!(inbox.first.is_none());
        wake.send(()).unwrap();
        let session = Session {
            inbox: Arc::new(Mutex::new(inbox)),
            _subscription: None,
        };
        let queued = session.inbox.clone();
        let first = started + Duration::from_millis(1);
        let producer = std::thread::spawn(move || {
            let mut inbox = queued.lock().unwrap();
            bytes[6] = 37;
            assert!(inbox.accept(protocol, &bytes, (2, first)));
            bytes[6] = 38;
            assert!(inbox.accept(protocol, &bytes, (3, first + Duration::from_millis(1))));
            let _ = wake.send(());
        });
        let report = session
            .wait_for_first_report(&events, started, Duration::from_secs(2))
            .unwrap();
        producer.join().unwrap();
        assert_eq!(report.observed, (2, first));
        assert_eq!(report.reading.percent(), Some(37));

        let submitted = first + Duration::from_millis(1);
        assert!(matches!(
            session.wait_for_first_report(&events, submitted, Duration::from_secs(2)),
            Err(error) if error.code() == Failure::InvalidReply
        ));
    }

    #[test]
    fn acceptance_keeps_first_valid_report_even_if_another_arrives_before_get_returns() {
        let start = Instant::now();
        let mut inbox = Inbox {
            first_since: Some(start + Duration::from_millis(1)),
            ..Inbox::default()
        };
        let mut frame = [0; 32];
        frame[..6].copy_from_slice(&[4, 1, 2, 2, 60, 0]);
        assert!(inbox.accept(Protocol::X23ProReceiver, &frame, (1, start)));
        assert!(inbox.first.is_none());
        let first = start + Duration::from_millis(50);
        assert!(inbox.accept(Protocol::X23ProReceiver, &frame, (2, first)));
        frame[4] = 61;
        assert!(inbox.accept(
            Protocol::X23ProReceiver,
            &frame,
            (3, start + Duration::from_millis(400))
        ));
        assert_eq!(inbox.first.as_ref().unwrap().observed.1, first);
        assert_eq!(inbox.first.as_ref().unwrap().reading.percent(), Some(60));
        assert_eq!(inbox.latest.as_ref().unwrap().reading.percent(), Some(61));
    }

    #[test]
    fn observation_keeps_packet_time_and_expires_or_retires() {
        let mut inbox = Inbox::default();
        let observed = Instant::now();
        let bytes = [0xbb, 0xb0, 0x42, 0x40, 0x06, 0x01, 37];
        assert!(inbox.accept(Protocol::RapooVt9Pro1k, &bytes, (10, observed)));
        assert!(!inbox.accept(Protocol::RapooVt9Pro1k, &bytes, (9, observed)));
        assert_eq!(
            inbox
                .observation(observed + Duration::from_secs(1))
                .unwrap()
                .observed,
            (10, observed)
        );
        assert!(
            matches!(inbox.observation(observed + STATUS_VALID_FOR), Err(e) if e.code() == Failure::SleepSuspected)
        );
        assert!(inbox.retire());
        assert!(!inbox.retire());
        assert!(!inbox.accept(Protocol::RapooVt9Pro1k, &bytes, (11, observed)));
        assert!(matches!(inbox.observation(observed), Err(e) if e.code() == Failure::ReadFailed));
    }

    #[test]
    fn repeated_bad_status_does_not_hide_a_fresh_value_and_recovers_on_next_valid_report() {
        let mut inbox = Inbox::default();
        let protocol = Protocol::RapooVt9Pro1k;
        let at = Instant::now();
        let valid = [0xbb, 0xb0, 0x42, 0x40, 0x06, 1, 37];
        let mut bad = valid;
        bad[6] = 255;
        assert!(inbox.accept(protocol, &bad, (1, at)));
        assert!(matches!(inbox.observation(at), Err(e) if e.code() == Failure::InvalidReply));
        assert!(!inbox.accept(protocol, &bad, (2, at + Duration::from_secs(1))));
        let good_at = at + Duration::from_secs(2);
        assert!(inbox.accept(protocol, &valid, (3, good_at)));
        assert!(!inbox.accept(protocol, &bad, (4, good_at + Duration::from_secs(1))));
        assert_eq!(
            inbox.invalid_until(),
            Some(good_at + Duration::from_secs(1) + STATUS_VALID_FOR)
        );
        assert_eq!(
            inbox
                .observation(good_at + Duration::from_secs(1))
                .unwrap()
                .reading
                .percent(),
            Some(37)
        );
        assert!(
            matches!(inbox.observation(good_at + STATUS_VALID_FOR), Err(e) if e.code() == Failure::InvalidReply)
        );
        assert!(
            matches!(inbox.observation(good_at + STATUS_VALID_FOR + Duration::from_secs(1)), Err(e) if e.code() == Failure::SleepSuspected)
        );
    }
}
