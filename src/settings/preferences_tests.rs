use super::*;

#[test]
fn update_proxy_defaults_to_system_and_preserves_opt_out() {
    let mut old: Settings =
        serde_json::from_str(r#"{"updates":{"preview":true,"auto_download":false}}"#).unwrap();
    assert!(old.updates.follow_system_proxy);
    old.updates.follow_system_proxy = false;
    let loaded: Settings = serde_json::from_str(&serde_json::to_string(&old).unwrap()).unwrap();
    assert!(!loaded.updates.follow_system_proxy);
    assert!(loaded.updates.preview);
    assert!(!loaded.updates.auto_download);
}

#[test]
fn notification_preferences_default_and_roundtrip() {
    let old: Settings = serde_json::from_str(r#"{"version":1,"threshold":30}"#).unwrap();
    assert_eq!(old.notifications.style, NotificationStyle::Windows);
    assert_eq!(old.notifications.transparency_percent, 20);
    assert!(old.notifications.sound && old.notifications.after_fullscreen);
    let json = r#"{"version":1,"threshold":10,"notifications":{"style":"overlay","sound":false,"after_fullscreen":false}}"#;
    let settings: Settings = serde_json::from_str(json).unwrap();
    let loaded: Settings =
        serde_json::from_str(&serde_json::to_string(&settings).unwrap()).unwrap();
    assert_eq!(loaded.threshold, 10);
    assert_eq!(loaded.notifications.style, NotificationStyle::Overlay);
    assert!(!loaded.notifications.sound);
    assert!(!loaded.notifications.after_fullscreen);
    assert_eq!(loaded.notifications.duration_secs, 6);
    assert_eq!(loaded.notifications.position, OverlayPosition::TopRight);
    for duration in [0, 1, 8, 31, u64::MAX] {
        let mut bad = loaded.clone();
        bad.notifications.duration_secs = duration;
        assert!(!bad.valid());
    }
    assert!(serde_json::from_str::<Settings>(r#"{"notifications":{"style":"invalid"}}"#).is_err());
}
#[test]
fn popup_transparency_roundtrips_and_rejects_invalid_saved_values() {
    for value in [0, 20, 50, 100] {
        let mut settings = Settings::default();
        settings.notifications.transparency_percent = value;
        assert!(settings.valid());
        let loaded: Settings =
            serde_json::from_str(&serde_json::to_string(&settings).unwrap()).unwrap();
        assert_eq!(loaded.notifications.transparency_percent, value);
        assert_eq!(loaded.threshold, settings.threshold);
    }
    for value in [101, 255] {
        let mut settings = Settings::default();
        settings.notifications.transparency_percent = value;
        assert!(!settings.valid());
    }
    assert!(
        serde_json::from_str::<Settings>(r#"{"notifications":{"transparency_percent":-1}}"#)
            .is_err()
    );
}
