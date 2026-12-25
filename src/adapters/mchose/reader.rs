use super::{a7, g75_usb, keyboard, profiles, yjx};
use crate::{
    adapters::device::{Device, Handle, Reply},
    battery::{Failure, Kind, Power, ReadError, Reading, Value},
};
use std::{
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};

#[cfg(test)]
mod tests;

fn check_epoch(generation: &AtomicU64, expected: u64) -> Result<(), ReadError> {
    if generation.load(Ordering::Acquire) != expected {
        return Err(ReadError::from_status(Failure::Cancelled, "Status051"));
    }
    Ok(())
}

fn check_transaction(
    generation: &AtomicU64,
    expected: u64,
    deadline: Instant,
) -> Result<(), ReadError> {
    check_epoch(generation, expected)?;
    if Instant::now() >= deadline {
        return Err(ReadError::from_status(Failure::Timeout, "Status055"));
    }
    Ok(())
}

pub struct Session {
    handle: Handle,
    protocol: profiles::MouseProtocol,
}

impl Session {
    pub fn open(device: &Device) -> Result<Self, ReadError> {
        let protocol = profiles::mouse_protocol(device)
            .ok_or_else(|| ReadError::from_status(Failure::Unsupported, "Status067"))?;
        let handle = Handle::open_status(device, "Status068")?;
        Ok(Self { handle, protocol })
    }

    pub fn query(
        &self,
        connection: &mut Option<bool>,
        generation: &AtomicU64,
        expected: u64,
    ) -> Result<Reading, ReadError> {
        if let profiles::MouseProtocol::Yjx { wired } = self.protocol {
            check_epoch(generation, expected)?;
            self.handle.flush("Status070")?;
            let deadline = Instant::now() + Duration::from_millis(1500);
            return yjx::read(wired, connection, |command| {
                query_yjx_packet(&self.handle, command, generation, expected, deadline)
            });
        }
        self.query_a7(generation, expected).map(Into::into)
    }

    fn query_a7(&self, generation: &AtomicU64, expected: u64) -> Result<a7::Reading, ReadError> {
        check_epoch(generation, expected)?;
        self.handle.flush("Status070")?;
        let deadline = Instant::now() + Duration::from_millis(3500);
        let mut last_error = ReadError::from_status(Failure::Timeout, "Status055");
        let mut busy_seen = false;
        for attempt in 0..5 {
            check_epoch(generation, expected)?;
            match query_a7_packet(&self.handle, generation, expected, deadline) {
                Ok(reading) => return Ok(reading),
                Err(error) => {
                    busy_seen |= error.code() == Failure::Busy;
                    last_error = if busy_seen && error.code() == Failure::Timeout {
                        ReadError::from_status(Failure::Busy, "Status028")
                    } else {
                        error
                    };
                }
            }
            if last_error.code() != Failure::Busy
                || attempt == 4
                || Instant::now() + Duration::from_millis(30) >= deadline
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        Err(last_error)
    }
}

fn query_yjx_packet(
    handle: &Handle,
    command: yjx::Command,
    generation: &AtomicU64,
    expected: u64,
    deadline: Instant,
) -> Result<Vec<u8>, ReadError> {
    let check = || check_transaction(generation, expected, deadline);
    let (mut reply, _) = Reply::request(
        handle,
        vec![0; yjx::REPORT_BYTES],
        yjx::request(command).to_vec(),
        deadline,
        check,
    )?;
    loop {
        let bytes = reply.next_frame()?;
        if bytes.is_empty() {
            return Err(ReadError::from_status(Failure::Disconnected, "Status056"));
        }
        if yjx::matches_reply(bytes, command)? {
            return Ok(bytes.to_vec());
        }
    }
}

fn query_a7_packet(
    handle: &Handle,
    generation: &AtomicU64,
    expected: u64,
    deadline: Instant,
) -> Result<a7::Reading, ReadError> {
    let check = || check_transaction(generation, expected, deadline);
    let (mut reply, _) =
        Reply::request(handle, vec![0; 64], a7::request().to_vec(), deadline, check)?;
    loop {
        let bytes = reply.next_frame()?;
        if bytes.is_empty() {
            return Err(ReadError::from_status(Failure::Disconnected, "Status056"));
        }
        if let Some(reading) = a7::parse(bytes)? {
            return Ok(reading);
        }
    }
}

pub fn query_keyboard(
    device: &Device,
    generation: &AtomicU64,
    expected: u64,
) -> Result<Reading, ReadError> {
    if !profiles::mchose_keyboard(device) {
        return Err(ReadError::from_status(Failure::Unsupported, "Status058"));
    }
    if profiles::g75_v2_wired(device) {
        return g75_usb::query(device, generation, expected);
    }
    let handle = Handle::open_status(device, "Status069")?;
    handle.flush("Status071")?;
    let deadline = Instant::now() + Duration::from_millis(1500);
    let layouts: &[bool] = if profiles::sinowealth_keyboard(device) {
        &[false]
    } else {
        &[true, false, true]
    };
    for &vendor in layouts {
        check_epoch(generation, expected)?;
        let attempt_deadline = deadline.min(Instant::now() + Duration::from_millis(400));
        let check = || check_transaction(generation, expected, attempt_deadline);
        let packet = if vendor {
            keyboard::vendor_request()
        } else {
            keyboard::request()
        };
        let (mut reply, _) = Reply::request(
            &handle,
            vec![0; 20],
            packet.to_vec(),
            attempt_deadline,
            check,
        )?;
        loop {
            let bytes = match reply.next_frame() {
                Ok(bytes) => bytes,
                Err(error) if error.code() == Failure::Timeout => break,
                Err(error) => return Err(error),
            };
            if bytes.is_empty() {
                return Err(ReadError::from_status(Failure::Disconnected, "Status057"));
            }
            if let Some(status) = keyboard::parse(bytes)
                .map_err(|key| ReadError::from_status(Failure::InvalidReply, key))?
            {
                return Ok(Reading {
                    value: Value::reported(status.percent),
                    kind: Kind::Keyboard,
                    power: Power::Unknown,
                    connected: true,
                });
            }
        }
        if Instant::now() >= deadline {
            break;
        }
    }
    Err(ReadError::from_status(Failure::SleepSuspected, "Status029"))
}
