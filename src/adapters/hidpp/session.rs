//! Lazy receiver registry and generation-fenced transactions.
use super::features::{CachedDevice, channel_error};
use super::{CollectionGroup, DIRECT_INDEX, Device, Observation, eligible_collection};
use hidpp::channel::HidppChannel;
use std::{
    collections::BTreeMap,
    future::Future,
    sync::{
        Arc, Mutex, OnceLock, Weak,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

const TRANSACTION_BUDGET: Duration = Duration::from_secs(3);
const REGISTRY_LIMIT: usize = 16;

pub(super) struct SharedReceiver {
    route: Arc<CollectionGroup>,
    state: Mutex<State>,
}
#[derive(Default)]
struct State {
    channel: Option<Arc<HidppChannel>>,
    devices: BTreeMap<u8, CachedDevice>,
    lifetime: Arc<AtomicU64>,
}
impl State {
    fn retire(&mut self) {
        self.lifetime.fetch_add(1, Ordering::AcqRel);
        self.devices.clear();
        self.channel = None;
    }
}
static RECEIVERS: OnceLock<Mutex<BTreeMap<String, Weak<SharedReceiver>>>> = OnceLock::new();
impl SharedReceiver {
    fn register(route: Arc<CollectionGroup>) -> Result<Arc<Self>, String> {
        if route.endpoints.is_empty() || route.endpoints.iter().any(|d| !eligible_collection(d)) {
            return Err("unsupported: wireless HID collection".into());
        }
        let mut registry = RECEIVERS
            .get_or_init(|| Mutex::new(BTreeMap::new()))
            .lock()
            .map_err(|_| "busy: wireless HID registry")?;
        registry.retain(|_, weak| weak.strong_count() > 0);
        if let Some(shared) = registry.get(&route.key).and_then(Weak::upgrade) {
            if shared.route != route {
                return Err("busy: previous wireless HID collection session still active".into());
            }
            return Ok(shared);
        }
        if registry.len() >= REGISTRY_LIMIT {
            return Err("budget_deferred: wireless receiver registry".into());
        }
        let shared = Arc::new(Self {
            route,
            state: Mutex::new(State::default()),
        });
        registry.insert(shared.route.key.clone(), Arc::downgrade(&shared));
        Ok(shared)
    }

    #[cfg(test)]
    pub(super) fn open_unifying(receiver: &super::Receiver) -> Result<Arc<Self>, String> {
        if !receiver.unifying_inventory_candidate() {
            return Err("unsupported: Unifying acceptance requires a qualified C52B".into());
        }
        Self::register(receiver.route.clone())
    }

    pub(super) fn with_channel<T>(
        &self,
        generation: &AtomicU64,
        expected: u64,
        deadline: Instant,
        request: impl FnOnce(&mut BTreeMap<u8, CachedDevice>, Arc<HidppChannel>) -> Result<T, String>,
    ) -> Result<T, String> {
        self.with_channel_using(
            generation,
            expected,
            deadline,
            |lifetime, lease| {
                let raw = super::transport::open(
                    &self.route.endpoints,
                    lifetime,
                    lease,
                    generation,
                    expected,
                    deadline,
                )?;
                drive(
                    async {
                        HidppChannel::from_raw_channel(raw)
                            .await
                            .map(Arc::new)
                            .map_err(channel_error)
                    },
                    generation,
                    expected,
                    deadline,
                )
            },
            request,
        )
    }

    pub(super) fn with_channel_using<T>(
        &self,
        generation: &AtomicU64,
        expected: u64,
        deadline: Instant,
        open: impl FnOnce(Arc<AtomicU64>, u64) -> Result<Arc<HidppChannel>, String>,
        request: impl FnOnce(&mut BTreeMap<u8, CachedDevice>, Arc<HidppChannel>) -> Result<T, String>,
    ) -> Result<T, String> {
        let mut state = loop {
            check(generation, expected, deadline)?;
            match self.state.try_lock() {
                Ok(state) => break state,
                Err(std::sync::TryLockError::WouldBlock) => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(_) => return Err("busy: wireless receiver session".into()),
            }
        };
        let result = (|| {
            check(generation, expected, deadline)?;
            if state.channel.is_none() {
                let lease = state.lifetime.load(Ordering::Acquire);
                state.channel = Some(open(state.lifetime.clone(), lease)?);
            }
            check(generation, expected, deadline)?;
            let channel = state
                .channel
                .as_ref()
                .ok_or("disconnected: wireless HID channel")?
                .clone();
            let value = request(&mut state.devices, channel)?;
            check(generation, expected, deadline)?;
            Ok(value)
        })();
        if result.is_err() {
            state.retire();
        }
        result
    }
}

pub struct Session {
    id: String,
    shared: Arc<SharedReceiver>,
    #[cfg(test)]
    slot: Option<super::tests::unifying::SlotBinding>,
}

impl Session {
    /// Lazy metadata/session acquisition. No hardware is queried here.
    pub fn open(device: &Device) -> Result<Self, String> {
        Ok(Self {
            id: device.id.clone(),
            shared: SharedReceiver::register(device.route.clone())?,
            #[cfg(test)]
            slot: device.slot,
        })
    }

    pub fn query(&self, generation: &AtomicU64, expected: u64) -> Result<Observation, String> {
        let deadline = Instant::now() + TRANSACTION_BUDGET;
        self.shared
            .with_channel(generation, expected, deadline, |devices, channel| {
                #[cfg(test)]
                if let Some(slot) = self.slot {
                    return drive(slot.read(&channel), generation, expected, deadline);
                }
                if let std::collections::btree_map::Entry::Vacant(entry) =
                    devices.entry(DIRECT_INDEX)
                {
                    let cached = drive(
                        CachedDevice::initialize(channel, DIRECT_INDEX),
                        generation,
                        expected,
                        deadline,
                    )?;
                    entry.insert(cached);
                }
                let cached = devices
                    .get(&DIRECT_INDEX)
                    .ok_or("disconnected: wireless slot")?;
                drive(cached.read(&self.id), generation, expected, deadline)
            })
    }
}
fn check(generation: &AtomicU64, expected: u64, deadline: Instant) -> Result<(), String> {
    if generation.load(Ordering::Acquire) != expected {
        Err("cancelled: transaction generation".into())
    } else if Instant::now() >= deadline {
        Err("timeout: transaction deadline".into())
    } else {
        Ok(())
    }
}
pub(super) fn drive<T, E: Into<String>>(
    future: impl Future<Output = Result<T, E>>,
    generation: &AtomicU64,
    expected: u64,
    deadline: Instant,
) -> Result<T, String> {
    futures::executor::block_on(async {
        let mut future = Box::pin(future);
        let request = Box::pin(futures::future::poll_fn(|cx| {
            if let Err(error) = check(generation, expected, deadline) {
                return std::task::Poll::Ready(Err(error));
            }
            match future.as_mut().poll(cx) {
                std::task::Poll::Ready(result) => {
                    std::task::Poll::Ready(result.map_err(Into::into))
                }
                std::task::Poll::Pending => std::task::Poll::Pending,
            }
        }));
        let cancelled = Box::pin(async {
            loop {
                check(generation, expected, deadline)?;
                futures_timer::Delay::new(Duration::from_millis(10)).await;
            }
        });
        match futures::future::select(request, cancelled).await {
            futures::future::Either::Left((result, _)) => {
                check(generation, expected, deadline)?;
                result
            }
            futures::future::Either::Right((result, _)) => {
                let result: Result<(), String> = result;
                Err(result
                    .err()
                    .unwrap_or_else(|| "cancelled: transaction".into()))
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::super::{enumerate_from, tests::interface};
    use super::*;
    #[test]
    fn shared_registry_reuses_receiver_gate_without_holding_hardware_resources() {
        let device = enumerate_from(&[interface("registry-direct", 0xb001, 1)])
            .direct
            .remove(0);
        let a = Session::open(&device).unwrap();
        let b = Session::open(&device).unwrap();
        assert!(Arc::ptr_eq(&a.shared, &b.shared));
        assert!(a.shared.state.lock().unwrap().channel.is_none());
        assert!(!format!("{device:?}").contains("synthetic"));
    }

    #[test]
    fn replacement_collection_cannot_inherit_the_old_session_for_the_same_container() {
        let endpoint = interface("registry-replacement", 0xb001, 1);
        let original = enumerate_from(std::slice::from_ref(&endpoint))
            .direct
            .remove(0);
        let old = Session::open(&original).unwrap();
        let mut changed_endpoint = endpoint;
        changed_endpoint.path = "replacement\0".encode_utf16().collect();
        let replacement = enumerate_from(&[changed_endpoint]).direct.remove(0);
        assert_eq!(original.gate_key(), replacement.gate_key());
        assert!(matches!(
            Session::open(&replacement),
            Err(error) if error == "busy: previous wireless HID collection session still active"
        ));
        drop(old);
        let new = Session::open(&replacement).unwrap();
        assert_eq!(
            new.shared.route.endpoints[0].path,
            replacement.route.endpoints[0].path
        );
    }
}
