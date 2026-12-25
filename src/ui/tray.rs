//! Tray rendering and shell registration.
use super::*;

impl App {
    pub(super) fn tray_anchor(&self) -> RECT {
        let identifier = NOTIFYICONIDENTIFIER {
            cbSize: size_of::<NOTIFYICONIDENTIFIER>() as u32,
            hWnd: self.host,
            uID: 1,
            guidItem: self.guid,
        };
        let mut anchor = RECT::default();
        // SAFETY: the shell only reads our identifier and writes the owned RECT/POINT buffers.
        unsafe {
            if Shell_NotifyIconGetRect(&identifier, &mut anchor) < 0 {
                let mut point = POINT::default();
                GetCursorPos(&mut point);
                anchor = RECT {
                    left: point.x,
                    top: point.y,
                    right: point.x.saturating_add(1),
                    bottom: point.y.saturating_add(1),
                };
            }
        }
        anchor
    }

    pub(super) fn tray_device_icon(&self, now: u64) -> icon::DeviceIcon {
        // A rescan clears the selected reading before it replaces the device list.
        let Some((reading, _)) = &self.last else {
            return icon::DeviceIcon::unknown(Kind::Other);
        };
        let Some(device) = self
            .devices
            .iter()
            .find(|d| Some(&d.id) == self.selected.as_ref())
        else {
            return icon::DeviceIcon::unknown(reading.kind);
        };
        if device.reading(now).is_some() {
            self.device_icon(device, reading)
        } else {
            icon::DeviceIcon::unknown(self.display_kind(device))
        }
    }

    pub(super) fn tray_data(&self) -> NOTIFYICONDATAW {
        // SAFETY: NOTIFYICONDATAW is plain data; zero is a valid pre-fill before the fields are set.
        unsafe {
            let mut data: NOTIFYICONDATAW = zeroed();
            data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
            data.hWnd = self.host;
            data.uID = 1;
            data.guidItem = self.guid;
            data
        }
    }
    pub(super) fn update_tray(&mut self, add: bool) -> Result<(), String> {
        if self.headless {
            return Ok(());
        }
        // SAFETY: data and the copied strings are owned local buffers valid for each synchronous shell call.
        unsafe {
            let taskbar = FindWindowW(wide("Shell_TrayWnd").as_ptr(), null());
            if !taskbar.is_null() {
                self.dpi = GetDpiForWindow(taskbar).max(96);
            }
            let size = GetSystemMetricsForDpi(SM_CXSMICON, self.dpi).max(16);
            let number = self.number();
            let device = self.tray_device_icon(settings::now());
            let style = device.appearance(self.dark, high_contrast());
            let show_percentage = self.config.show_battery_percentage;
            let displayed = device.displayed_percentage(show_percentage);
            let key = format!(
                "{}:{}:{size}:{:?}:{:?}:{displayed:?}",
                style.foreground, style.fill, device.fill, device.kind
            );
            let new_icon = if add || key != self.icon_key {
                Some(icon::create(device, style, size, show_percentage)?)
            } else {
                None
            };
            let mut data = self.tray_data();
            data.uFlags = NIF_GUID | NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP;
            data.uCallbackMessage = WM_TRAY;
            copy_wide(
                &mut data.szTip,
                &format!(
                    "{}{} · {}{} · {}",
                    if self.demo {
                        i18n::text("PreviewPrefix")
                    } else {
                        String::new()
                    },
                    self.device_name(),
                    number,
                    if self.last.as_ref().and_then(|(r, _)| r.percent()).is_some() && number != "--"
                    {
                        "%"
                    } else {
                        ""
                    },
                    i18n::status(&self.status())
                ),
            );
            if let Some(icon) = new_icon {
                data.uFlags |= NIF_ICON;
                data.hIcon = icon;
            }
            if Shell_NotifyIconW(if add { NIM_ADD } else { NIM_MODIFY }, &data) == 0 {
                if let Some(icon) = new_icon {
                    DestroyIcon(icon);
                }
                return Err(rust_i18n::t!(
                    "TrayUpdateFailed",
                    error = std::io::Error::last_os_error().to_string()
                )
                .into_owned());
            }
            if let Some(icon) = new_icon {
                if !self.icon.is_null() {
                    DestroyIcon(self.icon);
                }
                self.icon = icon;
                self.icon_key = key;
            }
            if add {
                data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
                Shell_NotifyIconW(NIM_SETVERSION, &data);
            }
            Ok(())
        }
    }
}
