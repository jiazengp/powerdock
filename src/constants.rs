//! Process-wide native identities shared by the host, Agent and UI integration.

pub const UI_EXECUTABLE: &str = "ui/PowerDockUI.exe";
pub const APP_ID: &str = "PowerDock.Native";
pub const HOST_CLASS: &str = "PowerDock.Host";
pub const HOST_TITLE: &str = "PowerDock Host";
pub const HOST_PREVIEW_TITLE: &str = "PowerDock Preview Host";
pub const HOST_MUTEX: &str = "Local\\PowerDock.Native";
pub const HOST_PREVIEW_MUTEX: &str = "Local\\PowerDock.Native.Preview";
pub const UPDATER_USER_AGENT: &str = "PowerDock-updater";
