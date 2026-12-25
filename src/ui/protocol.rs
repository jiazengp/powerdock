//! Numeric protocol shared with the native frontend.
use crate::agent;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_APP;

pub(super) const STATE_SINGLE: usize = 1;
pub(super) const REFRESH_DEVICE: usize = 2;
pub(super) const DEVICE_REMINDER: usize = 3;
pub(super) const PREFERENCE_PATCH: usize = 4;
pub(super) const STATE_START: usize = 5;
pub(super) const STATE_MORE: usize = 6;
pub(super) const STATE_END: usize = 7;
pub(super) const DEVICE_KIND: usize = 8;
pub(super) const TRAY_ANCHOR: usize = 9;
pub(super) const IGNORE_DEVICE: usize = 10;

pub(super) const WM_RESULT: u32 = WM_APP + 1;
pub(super) const WM_TRAY: u32 = WM_APP + 2;
pub(super) const WM_RESCAN: u32 = WM_APP + 5;
pub(super) const WM_OPEN: u32 = WM_APP + 6;
pub(super) const WM_UI_REGISTER: u32 = WM_APP + 7;
pub(super) const WM_UI_CLOSED: u32 = WM_APP + 8;
pub(super) const WM_UI_PAGE: u32 = WM_APP + 9;

pub(super) const REFRESH: u16 = 101;
pub(super) const EXIT: u16 = 103;
pub(super) const TEST_NOTICE: u16 = 105;
pub(super) const DIAGNOSTICS_LOGS: u16 = 106;
pub(super) const DIAGNOSTICS_EXPORT: u16 = 107;
pub(super) const UPDATE_CHECK: u16 = 700;
pub(super) const UPDATE_DOWNLOAD: u16 = 701;
pub(super) const UPDATE_APPLY: u16 = 702;

pub(super) const UI_SNAPSHOT_BYTES: usize = 8 * agent::MAX_BYTES;
