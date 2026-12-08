use super::*;
use crate::adapters::{device::output, gatt};
use crate::battery::ReadError;
use std::{
    sync::atomic::AtomicU64,
    time::{Duration, Instant},
};

pub(crate) enum Session {
    Listen(vendor_status::Session),
    Output,
}
impl Session {
    pub(crate) fn open(
        endpoint: &Endpoint,
        epoch: &AtomicU64,
        expected: u64,
        wake: gatt::Wake,
    ) -> Result<Self, ReadError> {
        endpoint.check()?;
        if let Some(protocol) = endpoint.profile.template.passive() {
            return vendor_status::Session::open_local(
                &endpoint.metadata,
                protocol,
                epoch,
                expected,
                wake,
            )
            .map(Self::Listen);
        }
        Ok(Self::Output)
    }
    pub(crate) fn observation(
        &self,
        endpoint: &Endpoint,
        epoch: &AtomicU64,
        expected: u64,
    ) -> Result<vendor_status::Observation, ReadError> {
        endpoint.check()?;
        match self {
            Self::Listen(session) => session.observation(),
            Self::Output => {
                let template = endpoint.profile.template;
                let request = template
                    .request(usize::from(endpoint.metadata.output_bytes))
                    .map_err(ReadError::from)?;
                let reading = output::query(
                    &endpoint.metadata,
                    template.descriptor().report_id,
                    request,
                    epoch,
                    expected,
                    Instant::now() + Duration::from_secs(2),
                    |bytes| template.parse(bytes),
                )
                .map_err(ReadError::from)?;
                Ok(vendor_status::Observation {
                    reading,
                    observed: (crate::settings::now(), Instant::now()),
                })
            }
        }
    }
    pub(crate) fn subscribed(&self) -> bool {
        matches!(self, Self::Listen(_))
    }
    pub(crate) fn invalid_until(&self) -> Option<Instant> {
        match self {
            Self::Listen(session) => session.invalid_until(),
            Self::Output => None,
        }
    }
}
