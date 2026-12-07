//! Drive verified receiver slots through the monitor without starting the desktop host.
use super::*;
use std::time::Instant;

const GENERATION: u64 = 1;

pub(crate) struct SlotMonitor {
    workers: Vec<Worker>,
    publisher: Publisher,
    controls: Controls,
    gate: Arc<Gate>,
}

impl SlotMonitor {
    pub(crate) fn new() -> Self {
        let mut policy = settings::ProviderPreferences::default();
        policy
            .enabled_experimental
            .insert(settings::Profile::LogitechHidppExperimental);
        Self {
            workers: Vec::new(),
            publisher: Publisher {
                latest: Arc::default(),
                generation: Arc::new(AtomicU64::new(GENERATION)),
                host: 0,
                message: 0,
            },
            controls: Controls::new(policy),
            gate: Arc::default(),
        }
    }

    pub(crate) fn replace_slots(
        &mut self,
        slots: Vec<hidpp::Device>,
    ) -> Result<Vec<Candidate>, String> {
        if !slots.iter().all(hidpp::Device::is_unifying_slot) {
            return Err("The isolated monitor accepts only verified Unifying slots".into());
        }
        let policy = self.controls.policy();
        let mut targets = Vec::new();
        discovery::attach_hidpp(&mut targets, slots);
        let catalog = discovery::prioritize_targets(&mut targets, &policy);
        reconcile_workers(&mut self.workers, &targets, &[], false, &self.controls);
        self.publisher.change(GENERATION, |state| {
            state.reconcile(&targets, &policy);
            state.catalog.clone_from(&catalog);
        });
        for target in targets {
            if !self.workers.iter().any(|worker| worker.id == target.id()) {
                self.workers.push(Worker::new(
                    target,
                    self.publisher.clone(),
                    self.controls.clone(),
                    self.gate.clone(),
                    None,
                    false,
                ));
            }
        }
        Ok(catalog)
    }

    pub(crate) fn refresh(&self, id: &str) -> Result<(), String> {
        let worker = self
            .workers
            .iter()
            .find(|worker| worker.id == id)
            .ok_or("No active worker for the slot")?;
        worker.refresh();
        Ok(())
    }

    pub(crate) fn accepts(&self, sample: &Sample) -> bool {
        self.controls
            .accepts(&sample.id, sample.session, sample.reader_epoch)
    }

    pub(crate) fn disable_reader(&self) {
        let mut policy = self.controls.policy();
        policy
            .disabled_readers
            .insert(settings::Reader::LogitechHidpp);
        self.controls.apply(policy);
    }

    pub(crate) fn contains(&self, id: &str) -> bool {
        self.publisher.latest.lock().is_ok_and(|latest| {
            latest
                .as_ref()
                .is_some_and(|snapshot| snapshot.devices.iter().any(|sample| sample.id == id))
        })
    }

    pub(crate) fn wait_sample(
        &self,
        id: &str,
        matches: impl Fn(&Sample) -> bool,
    ) -> Result<Sample, String> {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let latest = self
                .publisher
                .latest
                .lock()
                .map_err(|_| "Monitor snapshot is unavailable")?;
            if let Some(sample) = latest.as_ref().and_then(|snapshot| {
                snapshot
                    .devices
                    .iter()
                    .find(|sample| sample.id == id && matches(sample))
                    .cloned()
            }) {
                return Ok(sample);
            }
            drop(latest);
            if Instant::now() >= deadline {
                return Err("The slot worker did not publish the expected observation".into());
            }
            thread::sleep(Duration::from_millis(10));
        }
    }
}
