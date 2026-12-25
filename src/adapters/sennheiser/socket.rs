//! Nonblocking RFCOMM I/O bounded by the caller deadline and generation.
use super::*;
use crate::battery::{Failure, ReadError};

pub(super) struct Winsock;
impl Drop for Winsock {
    fn drop(&mut self) {
        // SAFETY: Winsock is a zero-sized guard created only after a successful WSAStartup.
        unsafe {
            WSACleanup();
        }
    }
}
pub(super) struct Socket(pub(super) SOCKET);
impl Drop for Socket {
    fn drop(&mut self) {
        // SAFETY: Socket owns the only copy of this socket descriptor and closes it exactly once.
        unsafe {
            closesocket(self.0);
        }
    }
}
pub(super) fn net_error(key: &'static str) -> ReadError {
    // SAFETY: reads the calling thread's last Winsock error; no pointers are involved.
    let code = unsafe { WSAGetLastError() };
    ReadError::from_status_detail(Failure::ReadFailed, key, format!("WinSock {code}"))
}
pub(super) fn active(
    deadline: Instant,
    generation: &AtomicU64,
    expected: u64,
) -> Result<(), ReadError> {
    if generation.load(Ordering::Acquire) != expected {
        return Err(ReadError::from_status(Failure::Cancelled, "Status051"));
    }
    if Instant::now() >= deadline {
        return Err(ReadError::from_status(Failure::Timeout, "Status091"));
    }
    Ok(())
}
impl Socket {
    pub(super) fn wait(
        &self,
        write: bool,
        deadline: Instant,
        generation: &AtomicU64,
        expected: u64,
    ) -> Result<(), ReadError> {
        loop {
            active(deadline, generation, expected)?;
            let mut ready = FD_SET {
                fd_count: 1,
                ..Default::default()
            };
            ready.fd_array[0] = self.0;
            let mut failed = ready;
            let remaining = deadline
                .saturating_duration_since(Instant::now())
                .min(Duration::from_millis(50));
            let timeout = TIMEVAL {
                tv_sec: 0,
                tv_usec: remaining.as_micros().max(1) as i32,
            };
            // SAFETY: ready/failed describe one live socket and timeout is a live TIMEVAL for the duration of the call.
            let rc = unsafe {
                select(
                    0,
                    if write { null_mut() } else { &mut ready },
                    if write { &mut ready } else { null_mut() },
                    &mut failed,
                    &timeout,
                )
            };
            if rc == SOCKET_ERROR {
                return Err(net_error("Status094"));
            }
            if failed.fd_count > 0 {
                return Err(net_error("Status093"));
            }
            if ready.fd_count > 0 {
                return Ok(());
            }
        }
    }
    pub(super) fn write(
        &self,
        bytes: &[u8],
        deadline: Instant,
        generation: &AtomicU64,
        expected: u64,
    ) -> Result<(), ReadError> {
        let mut offset = 0;
        while offset < bytes.len() {
            active(deadline, generation, expected)?;
            // SAFETY: bytes[offset..] is a live slice and its length is passed exactly to send.
            let n = unsafe {
                send(
                    self.0,
                    bytes[offset..].as_ptr(),
                    (bytes.len() - offset) as i32,
                    0,
                )
            };
            if n > 0 {
                offset += n as usize;
            // SAFETY: reads the calling thread's last Winsock error; no pointers are involved.
            } else if n == SOCKET_ERROR && unsafe { WSAGetLastError() } == WSAEWOULDBLOCK {
                self.wait(true, deadline, generation, expected)?;
            } else {
                return Err(net_error("Status098"));
            }
        }
        Ok(())
    }
    pub(super) fn read(
        &self,
        buffer: &mut [u8],
        deadline: Instant,
        generation: &AtomicU64,
        expected: u64,
    ) -> Result<usize, ReadError> {
        loop {
            active(deadline, generation, expected)?;
            // SAFETY: buffer is a live writable slice and its length is passed exactly to recv.
            let n = unsafe { recv(self.0, buffer.as_mut_ptr(), buffer.len() as i32, 0) };
            if n > 0 {
                return Ok(n as usize);
            }
            if n == 0 {
                return Err(ReadError::from_status(Failure::Disconnected, "Status085"));
            }
            // SAFETY: reads the calling thread's last Winsock error; no pointers are involved.
            if unsafe { WSAGetLastError() } != WSAEWOULDBLOCK {
                return Err(net_error("Status097"));
            }
            self.wait(false, deadline, generation, expected)?;
        }
    }
}
