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

    // Adapter wire messages still carry these ASCII prefixes.
    fn from_wire(message: &str) -> Self {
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

#[derive(Clone, Debug)]
enum Origin {
    Pending,
    Keyed(&'static str),
    KeyedDetail(&'static str, String),
    Text(String),
}

#[derive(Clone, Debug)]
pub struct ReadError {
    code: Failure,
    origin: Origin,
}
impl ReadError {
    pub fn new(code: Failure, message: impl Into<String>) -> Self {
        Self {
            code,
            origin: Origin::Text(message.into()),
        }
    }
    pub fn from_status(code: Failure, key: &'static str) -> Self {
        Self {
            code,
            origin: Origin::Keyed(key),
        }
    }
    pub fn from_status_detail(code: Failure, key: &'static str, detail: impl Into<String>) -> Self {
        Self {
            code,
            origin: Origin::KeyedDetail(key, detail.into()),
        }
    }
    pub fn code(&self) -> Failure {
        self.code
    }
    pub fn reported_code(&self) -> Option<Failure> {
        (!self.is_pending()).then_some(self.code)
    }
    pub fn pending() -> Self {
        Self {
            code: Failure::ReadFailed,
            origin: Origin::Pending,
        }
    }
    pub fn is_pending(&self) -> bool {
        matches!(self.origin, Origin::Pending)
    }
    pub(crate) fn localized(&self) -> String {
        match &self.origin {
            Origin::Pending => crate::i18n::text("Status019"),
            Origin::Keyed(key) => crate::i18n::text(key),
            Origin::KeyedDetail(key, detail) => {
                format!("{}: {detail}", crate::i18n::text(key))
            }
            Origin::Text(message) => crate::i18n::status(message),
        }
    }
    fn wire_message(&self) -> String {
        match &self.origin {
            Origin::Pending => rust_i18n::t!("Status019", locale = "zh-CN").into_owned(),
            Origin::Keyed(key) => {
                let key = *key;
                rust_i18n::t!(key, locale = "zh-CN").into_owned()
            }
            Origin::KeyedDetail(key, detail) => {
                let key = *key;
                format!("{}：{detail}", rust_i18n::t!(key, locale = "zh-CN"))
            }
            Origin::Text(message) => message.clone(),
        }
    }
}
impl std::fmt::Display for ReadError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.wire_message())
    }
}
impl std::error::Error for ReadError {}
impl Serialize for ReadError {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.wire_message())
    }
}
impl From<String> for ReadError {
    fn from(message: String) -> Self {
        Self::new(Failure::from_wire(&message), message)
    }
}
impl From<&str> for ReadError {
    fn from(message: &str) -> Self {
        Self::new(Failure::from_wire(message), message)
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
        let detailed =
            ReadError::from_status_detail(Failure::ReadFailed, "Status068", "os error 5");
        assert_eq!(json!(detailed), "无法访问鼠标状态接口：os error 5");
        assert!(!localized.is_pending());
        assert!(ReadError::pending().is_pending());
    }
}
