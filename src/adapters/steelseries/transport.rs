//! Native transport for the exact SteelSeries direct-percent allowlist.
use super::{parse, profile, request};
use crate::adapters::device::{Device, output};
use std::{sync::atomic::AtomicU64, time::Instant};

pub(crate) fn query(
    device: &Device,
    epoch: &AtomicU64,
    expected: u64,
    deadline: Instant,
) -> Result<crate::battery::Reading, String> {
    let profile = profile(device).ok_or("unsupported: SteelSeries collection")?;
    let request = request(profile, usize::from(device.output_bytes))?;
    output::query(device, 0, request, epoch, expected, deadline, |bytes| {
        parse(profile, bytes)
    })
}
