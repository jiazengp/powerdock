//! Stable acquisition codes and human-readable messages.
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Failure {
    Busy,
    SleepSuspected,
    Timeout,
    AccessDenied,
    Unsupported,
    Cancelled,
    BudgetDeferred,
    Disconnected,
    InvalidReply,
    ReadFailed,
}

impl Failure {
    pub fn soft(self) -> bool {
        matches!(
            self,
            Self::Busy | Self::SleepSuspected | Self::BudgetDeferred
        )
    }

    // Compatibility for older adapters that still return text.
    fn from_legacy(message: &str) -> Self {
        match message.split(':').next().unwrap_or_default() {
            "busy" => Self::Busy,
            "timeout" => Self::Timeout,
            "access_denied" => Self::AccessDenied,
            "unsupported" => Self::Unsupported,
            "cancelled" => Self::Cancelled,
            "budget_deferred" => Self::BudgetDeferred,
            "disconnected" => Self::Disconnected,
            "invalid_reply" => Self::InvalidReply,
            _ => Self::ReadFailed,
        }
    }
}

const PENDING_MESSAGE: &str = "正在查询电量…";

#[derive(Clone, Debug, thiserror::Error, Serialize)]
#[error("{message}")]
#[serde(transparent)]
pub struct ReadError {
    #[serde(skip)]
    code: Failure,
    message: String,
}
impl ReadError {
    pub fn new(code: Failure, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
    pub fn from_status(code: Failure, key: &str) -> Self {
        // The legacy wire message stays canonical. The UI translates it when displayed.
        Self::new(code, rust_i18n::t!(key, locale = "zh-CN"))
    }
    pub fn code(&self) -> Failure {
        self.code
    }
    pub fn reported_code(&self) -> Option<Failure> {
        (!self.is_pending()).then_some(self.code)
    }
    pub fn message(&self) -> &str {
        &self.message
    }
    pub fn pending() -> Self {
        Self::new(Failure::ReadFailed, PENDING_MESSAGE)
    }
    pub fn is_pending(&self) -> bool {
        self.message == PENDING_MESSAGE
    }
}
impl From<String> for ReadError {
    fn from(message: String) -> Self {
        Self::new(Failure::from_legacy(&message), message)
    }
}
impl From<&str> for ReadError {
    fn from(message: &str) -> Self {
        Self::new(Failure::from_legacy(message), message)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn messages_and_stable_codes_are_independent() {
        let error = ReadError::new(Failure::Timeout, "Timed out while reading");
        assert_eq!(error.code(), Failure::Timeout);
        assert_eq!(json!(error.code()), "timeout");
        assert_eq!(
            json!(Err::<(), _>(error)),
            json!({"Err":"Timed out while reading"})
        );
        assert_eq!(
            ReadError::from("busy: device did not answer").code(),
            Failure::Busy
        );
        let localized = ReadError::from_status(Failure::Busy, "StatusHidFeatureBusy");
        assert_eq!(localized.code(), Failure::Busy);
        assert_eq!(json!(localized), "HID Feature 集合被独占");
    }
}
