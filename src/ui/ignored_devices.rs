//! One persistent ignore policy shared by all frontend device menus.
use super::*;
use serde::Deserialize;

pub(super) const SET_IGNORED_TAG: usize = 10;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SetIgnoredDevice {
    id: String,
    #[serde(default)]
    token: String,
    ignored: bool,
}

impl App {
    pub(super) fn is_ignored_device(&self, id: &str) -> bool {
        self.config.ignored_devices.contains_key(id)
            || self.directory.as_ref().is_some_and(|directory| {
                self.config
                    .ignored_devices
                    .keys()
                    .any(|saved| directory.is_confirmed_alias(saved, id))
            })
    }

    pub(super) fn configure_ignored_device(
        &mut self,
        request: SetIgnoredDevice,
        save: impl FnOnce(&Settings) -> Result<(), String>,
    ) -> Result<(), device_types::DeviceKindError> {
        use device_types::DeviceKindError;
        let SetIgnoredDevice { id, token, ignored } = request;
        if self.demo || !settings::device_id_valid(&id) {
            return Err(DeviceKindError::Unavailable);
        }
        let mut next = self.config.clone();
        if ignored {
            if self.validate_device_identity(&id, &token) != Some(true)
                || (next.ignored_devices.len() >= 32 && !next.ignored_devices.contains_key(&id))
            {
                return Err(DeviceKindError::Unavailable);
            }
            let device = self
                .devices
                .iter()
                .find(|device| device.id == id)
                .ok_or(DeviceKindError::Unavailable)?;
            let name: String = device
                .name
                .chars()
                .filter(|c| !c.is_control())
                .take(96)
                .collect();
            next.ignored_devices.insert(
                id.clone(),
                if name.is_empty() {
                    "PowerDock".into()
                } else {
                    name
                },
            );
        } else if next.ignored_devices.remove(&id).is_none() {
            return Err(DeviceKindError::Unavailable);
        }
        // Commit first: a failed disk write must leave the live list and alerts intact.
        save(&next).map_err(DeviceKindError::Save)?;
        self.config = next;
        if ignored {
            self.notice_queue.remove(&id);
            self.devices.retain(|device| device.id != id);
            self.select_current();
        } else {
            self.refresh(true);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restore_persists_before_changing_live_policy_and_preview_never_writes() {
        let mut app = crate::ui::observation_contract_tests::app();
        app.config
            .ignored_devices
            .insert("saved".into(), "Mouse".into());
        let request = || SetIgnoredDevice {
            id: "saved".into(),
            token: String::new(),
            ignored: false,
        };
        assert!(
            app.configure_ignored_device(request(), |_| panic!("preview must not save"))
                .is_err()
        );
        app.demo = false;
        assert!(matches!(
            app.configure_ignored_device(request(), |_| Err("disk full".into())),
            Err(device_types::DeviceKindError::Save(_))
        ));
        assert!(app.config.ignored_devices.contains_key("saved"));
        app.configure_ignored_device(request(), |settings| {
            assert!(!settings.ignored_devices.contains_key("saved"));
            Ok(())
        })
        .unwrap();
        assert!(app.config.ignored_devices.is_empty());
    }

    #[test]
    fn stale_or_unverified_identity_cannot_be_ignored() {
        let mut app = crate::ui::observation_contract_tests::app();
        app.demo = false;
        let id = app.devices[0].id.clone();
        assert!(
            app.configure_ignored_device(
                SetIgnoredDevice {
                    id,
                    token: "stale".into(),
                    ignored: true
                },
                |_| panic!("unverified identity must not save")
            )
            .is_err()
        );
        assert!(app.config.ignored_devices.is_empty());
    }
}
