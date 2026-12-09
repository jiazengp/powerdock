//! Device type preferences for the native UI and its presentation surfaces.
use super::*;
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

#[cfg(test)]
mod tests;

pub(super) const SET_DEVICE_KIND_TAG: usize = 8;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SetDeviceKind {
    id: String,
    token: String,
    choice: String,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum DeviceKindError {
    Unavailable,
    Save(String),
}

#[derive(Default)]
pub(super) struct DeviceTypes {
    next_token: u64,
    identity_version: (u64, u64),
    live: BTreeMap<String, Connection>,
}

struct Connection {
    worker: u64,
    epoch: u64,
    token: u64,
    can_save: bool,
    temporary: Option<Kind>,
}

impl App {
    pub(super) fn reconcile_device_types(
        &mut self,
        samples: &[battery::Sample],
        blocked: &BTreeSet<String>,
        identity_version: (u64, u64),
    ) {
        self.device_types.identity_version = identity_version;
        let mut previous: BTreeMap<_, _> = std::mem::take(&mut self.device_types.live)
            .into_iter()
            .map(|(id, connection)| (connection.worker, (id, connection)))
            .collect();
        for sample in samples
            .iter()
            .filter(|sample| sample.session != 0 && sample.connection_status() != Some(false))
        {
            let can_save = self.directory.as_ref().is_some_and(|directory| {
                directory.has_physical_identity(&sample.id, &sample.identity)
            }) && !blocked.contains(&sample.id);
            let mut connection = previous
                .remove(&sample.session)
                .filter(|(id, connection)| {
                    connection.epoch == sample.connection_epoch
                        && (*id == sample.id
                            || (connection.can_save
                                && self.directory.as_ref().is_some_and(|directory| {
                                    directory.is_confirmed_alias(id, &sample.id)
                                })))
                })
                .map(|(_, connection)| connection)
                .unwrap_or_else(|| {
                    self.device_types.next_token += 1;
                    Connection {
                        worker: sample.session,
                        epoch: sample.connection_epoch,
                        token: self.device_types.next_token,
                        can_save,
                        temporary: None,
                    }
                });
            connection.can_save = can_save;
            self.device_types.live.insert(sample.id.clone(), connection);
        }
    }

    fn device_kind_override(&self, id: &str) -> Option<Kind> {
        let connection = self.device_types.live.get(id)?;
        connection.temporary.or_else(|| {
            if connection.can_save {
                self.config.device_kind_overrides.get(id).copied()
            } else {
                None
            }
        })
    }

    pub(super) fn display_kind(&self, device: &Tracked) -> Kind {
        self.device_kind_override(&device.id)
            .unwrap_or_else(|| device.detected_kind())
    }

    pub(super) fn device_kind_state(&self, device: &Tracked, now: u64) -> serde_json::Value {
        let connection = self.device_types.live.get(&device.id);
        let token = connection
            .filter(|_| !self.demo && device.visible(now))
            .map(|connection| connection.token.to_string())
            .unwrap_or_default();
        serde_json::json!({
            "token": token,
            "choice": self.device_kind_override(&device.id).map_or_else(
                || serde_json::json!("auto"),
                |kind| serde_json::json!(kind)
            ),
            "connection_only": connection.is_some_and(|c| !c.can_save || c.temporary.is_some()),
            "persistent": connection.is_some_and(|c| c.can_save)
        })
    }

    pub(super) fn device_icon(&self, device: &Tracked, reading: &Reading) -> icon::DeviceIcon {
        icon::DeviceIcon {
            kind: self.display_kind(device),
            ..icon::DeviceIcon::from_reading(reading)
        }
    }

    pub(super) fn validate_device_identity(&self, id: &str, token: &str) -> Option<bool> {
        let token = token.parse::<u64>().ok()?;
        if self.demo
            || !self
                .devices
                .iter()
                .any(|device| device.id == id && device.visible(settings::now()))
        {
            return None;
        }
        let connection = self
            .device_types
            .live
            .get(id)
            .filter(|connection| connection.token == token)?;
        if !self.controls.is_current_connection(
            &self.latest,
            &self.generation,
            connection.worker,
            connection.epoch,
            self.device_types.identity_version,
        ) {
            return None;
        }
        Some(connection.can_save)
    }

    pub(super) fn configure_device_kind(
        &mut self,
        request: SetDeviceKind,
        save: impl FnOnce(&Settings) -> Result<(), String>,
    ) -> Result<(), DeviceKindError> {
        let SetDeviceKind { id, token, choice } = request;
        self.validate_device_identity(&id, &token)
            .ok_or(DeviceKindError::Unavailable)?;
        let connection = self
            .device_types
            .live
            .get_mut(&id)
            .ok_or(DeviceKindError::Unavailable)?;
        let choice = if choice == "auto" {
            None
        } else {
            Some(
                serde_json::from_value::<Kind>(serde_json::Value::String(choice))
                    .map_err(|_| DeviceKindError::Unavailable)?,
            )
        };
        if connection.can_save {
            if self.config.device_kind_overrides.get(&id).copied() != choice {
                let mut next = self.config.clone();
                if let Some(kind) = choice {
                    next.device_kind_overrides.insert(id, kind);
                } else {
                    next.device_kind_overrides.remove(&id);
                }
                save(&next).map_err(DeviceKindError::Save)?;
                self.config = next;
            }
            connection.temporary = None;
        } else {
            connection.temporary = choice;
        }
        Ok(())
    }
}
