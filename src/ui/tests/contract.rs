//! Guards the JSON contract between the Rust host and the C++ WinUI frontend.
//!
//! The frontend reads keys with `GetNamed*`, which returns a default value for a
//! missing key instead of failing. That silence is exactly what makes a renamed
//! Rust field ship as a stale UI. This test extracts the receiver and key of
//! every native read, resolves the receiver to its JSON path, and checks both
//! the path and the value type against what the host emits.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde_json::Value;

#[derive(Debug, Eq, PartialEq)]
enum Expected {
    Any,
    Array,
    Bool,
    Number,
    Object,
    String,
}

impl Expected {
    fn from_getter(getter: &str) -> Option<Self> {
        Some(match getter {
            "Array" => Self::Array,
            "Boolean" => Self::Bool,
            "Number" => Self::Number,
            "Object" => Self::Object,
            "String" => Self::String,
            "Value" => Self::Any,
            _ => return None,
        })
    }

    fn describe(&self) -> &'static str {
        match self {
            Self::Any => "any",
            Self::Array => "array",
            Self::Bool => "boolean",
            Self::Number => "number",
            Self::Object => "object",
            Self::String => "string",
        }
    }
}

#[derive(Debug)]
enum Schema {
    Null,
    Bool,
    Number,
    String,
    Object(BTreeMap<String, Self>),
    Array(Box<Self>),
    Mixed,
}

impl Schema {
    fn from_value(value: &Value) -> Self {
        match value {
            Value::Null => Self::Null,
            Value::Bool(_) => Self::Bool,
            Value::Number(_) => Self::Number,
            Value::String(_) => Self::String,
            Value::Array(items) => {
                Self::Array(Box::new(items.iter().fold(Self::Null, |schema, item| {
                    schema.merge(Self::from_value(item))
                })))
            }
            Value::Object(entries) => Self::Object(
                entries
                    .iter()
                    .map(|(key, value)| (key.clone(), Self::from_value(value)))
                    .collect(),
            ),
        }
    }

    fn merge(self, other: Self) -> Self {
        match (self, other) {
            // A null sample says "key exists", not "this is the wire type".
            (Self::Null, other) | (other, Self::Null) => other,
            (Self::Object(mut left), Self::Object(right)) => {
                for (key, value) in right {
                    match left.entry(key) {
                        std::collections::btree_map::Entry::Occupied(mut entry) => {
                            let previous = std::mem::replace(entry.get_mut(), Self::Null);
                            *entry.get_mut() = previous.merge(value);
                        }
                        std::collections::btree_map::Entry::Vacant(entry) => {
                            entry.insert(value);
                        }
                    }
                }
                Self::Object(left)
            }
            (Self::Array(left), Self::Array(right)) => Self::Array(Box::new(left.merge(*right))),
            (Self::Bool, Self::Bool) => Self::Bool,
            (Self::Number, Self::Number) => Self::Number,
            (Self::String, Self::String) => Self::String,
            (Self::Mixed, _) | (_, Self::Mixed) => Self::Mixed,
            _ => Self::Mixed,
        }
    }

    fn accepts(&self, expected: &Expected) -> bool {
        match expected {
            Expected::Any => true,
            Expected::Array => matches!(self, Self::Array(_)),
            Expected::Bool => matches!(self, Self::Bool),
            Expected::Number => matches!(self, Self::Number),
            Expected::Object => matches!(self, Self::Object(_)),
            Expected::String => matches!(self, Self::String),
        }
    }

    fn describe(&self) -> &'static str {
        match self {
            Self::Null => "null",
            Self::Bool => "boolean",
            Self::Number => "number",
            Self::String => "string",
            Self::Object(_) => "object",
            Self::Array(_) => "array",
            Self::Mixed => "mixed",
        }
    }
}

fn resolve<'a>(root: &'a Schema, path: &str) -> Option<&'a Schema> {
    let mut node = root;
    for part in path.split('.') {
        let (name, element) = part
            .strip_suffix("[]")
            .map_or((part, false), |name| (name, true));
        let Schema::Object(entries) = node else {
            return None;
        };
        node = entries.get(name)?;
        if element {
            let Schema::Array(item) = node else {
                return None;
            };
            node = item;
        }
    }
    Some(node)
}

fn default_variables() -> HashMap<String, String> {
    [
        ("data", ""),
        ("latestState", ""),
        ("state", ""),
        ("device", "devices[]"),
        ("item", "devices[]"),
        ("battery", "devices[].battery"),
        ("reminder", "devices[].reminder"),
        ("identity", "devices[].kind_settings"),
        ("settings", "devices[].kind_settings"),
        ("budget", "read_budget"),
        ("diagnostics", "diagnostics"),
        ("notice", "notification_preferences"),
        ("prefs", "update_preferences"),
        ("update", "updates"),
        ("line", "recent_logs[]"),
        ("devices", "devices"),
    ]
    .into_iter()
    .map(|(name, path)| (name.to_owned(), path.to_owned()))
    .collect()
}

fn child_path(base: &str, key: &str) -> String {
    if base.is_empty() {
        key.to_owned()
    } else {
        format!("{base}.{key}")
    }
}

fn element_path(path: &str) -> String {
    if path.ends_with("[]") {
        path.to_owned()
    } else {
        format!("{path}[]")
    }
}

struct ReadPatterns {
    get_named: regex::Regex,
    lookup: regex::Regex,
    assignment: regex::Regex,
    named_assignment: regex::Regex,
    object_at: regex::Regex,
    object: regex::Regex,
    loop_variable: regex::Regex,
    lambda_variable: regex::Regex,
    none_of: regex::Regex,
}

impl ReadPatterns {
    fn new() -> Self {
        Self {
            get_named: regex::Regex::new(
                r#"(?P<receiver>[A-Za-z_][A-Za-z0-9_]*)(?:\.GetObject\(\))?\.GetNamed(?P<getter>[A-Za-z]+)\(L"(?P<key>[^"]+)""#,
            )
            .expect("valid GetNamed pattern"),
            lookup: regex::Regex::new(
                r#"(?P<receiver>[A-Za-z_][A-Za-z0-9_]*)\.Lookup\(L"(?P<key>[^"]+)""#,
            )
            .expect("valid Lookup pattern"),
            assignment: regex::Regex::new(
                r"^\s*(?:const\s+)?(?:auto|JsonObject|JsonArray|hstring|std::wstring|bool|int|uint32_t|size_t)\s*(?:const\s*)?&?\s*(?P<variable>[A-Za-z_][A-Za-z0-9_]*)\s*=\s*(?P<rhs>.+);",
            )
            .expect("valid assignment pattern"),
            named_assignment: regex::Regex::new(
                r#"(?P<receiver>[A-Za-z_][A-Za-z0-9_]*)\.GetNamed(?:Array|Object)\(L"(?P<key>[^"]+)""#,
            )
            .expect("valid named assignment pattern"),
            object_at: regex::Regex::new(
                r"(?P<receiver>[A-Za-z_][A-Za-z0-9_]*)\.GetObjectAt\(",
            )
            .expect("valid GetObjectAt pattern"),
            object: regex::Regex::new(
                r"(?P<receiver>[A-Za-z_][A-Za-z0-9_]*)\.GetObject\(\)",
            )
            .expect("valid GetObject pattern"),
            loop_variable: regex::Regex::new(
                r"for\s*\(\s*auto\s+(?:const\s*)?&\s*(?P<variable>[A-Za-z_][A-Za-z0-9_]*)\s*:\s*(?P<array>[A-Za-z_][A-Za-z0-9_]*)",
            )
            .expect("valid loop pattern"),
            lambda_variable: regex::Regex::new(
                r"[\[(]\s*auto\s+const\s*&\s*(?P<variable>[A-Za-z_][A-Za-z0-9_]*)\s*[)\]]",
            )
            .expect("valid lambda pattern"),
            none_of: regex::Regex::new(
                r"none_of\(\s*(?P<array>[A-Za-z_][A-Za-z0-9_]*)\.begin\(\)",
            )
            .expect("valid none_of pattern"),
        }
    }

    fn resolve_assignment(&self, rhs: &str, variables: &HashMap<String, String>) -> Option<String> {
        if let Some(captures) = self.named_assignment.captures(rhs) {
            let base = variables.get(captures.name("receiver")?.as_str())?;
            let mut path = child_path(base, captures.name("key")?.as_str());
            if rhs.contains(".GetObjectAt(") {
                path = element_path(&path);
            }
            return Some(path);
        }
        if let Some(captures) = self.object_at.captures(rhs) {
            return variables
                .get(captures.name("receiver")?.as_str())
                .map(|path| element_path(path));
        }
        if let Some(captures) = self.object.captures(rhs) {
            return variables
                .get(captures.name("receiver")?.as_str())
                .map(|path| element_path(path));
        }
        if rhs.contains("FindDevice(") {
            return Some("devices[]".to_owned());
        }
        if rhs.contains("latestState") || rhs.contains("JsonObject::Parse") {
            return Some(String::new());
        }
        None
    }
}

fn ui_sources() -> Vec<std::path::PathBuf> {
    let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("ui");
    let mut pending = vec![directory];
    let mut sources = Vec::new();
    while let Some(directory) = pending.pop() {
        for entry in std::fs::read_dir(directory).expect("ui directory is readable") {
            let entry = entry.expect("ui entry is readable");
            let path = entry.path();
            let name = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("");
            if entry
                .file_type()
                .expect("ui entry type is readable")
                .is_dir()
            {
                if !matches!(
                    name,
                    "packages" | "obj" | "x64" | "Generated Files" | "smoke"
                ) {
                    pending.push(path);
                }
            } else if matches!(
                path.extension().and_then(|extension| extension.to_str()),
                Some("cpp" | "h")
            ) && !name.ends_with("Smoke.cpp")
                && !name.ends_with(".g.cpp")
                && !name.ends_with(".g.h")
                && name != "pch.cpp"
            {
                sources.push(path);
            }
        }
    }
    sources.sort();
    assert!(
        !sources.is_empty(),
        "no production WinUI sources were found"
    );
    sources
}

#[test]
fn frontend_json_reads_match_the_host_paths_and_types() {
    let sources = ui_sources();
    let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("ui");
    for relative in [
        "core/DeviceState.h",
        "devices/DeviceIgnore.cpp",
        "settings/SettingsPages.cpp",
        "shell/TrayFlyout.cpp",
    ] {
        assert!(
            sources.contains(&directory.join(relative)),
            "missing {relative}"
        );
    }
    let app = super::app();
    let mut snapshot = app.state_snapshot(true);
    snapshot["recent_logs"] = crate::diagnostics::tests_support::recent_contract_records();
    snapshot["ignored_devices"] = serde_json::json!([
        {"id": "ignored-fixture", "name": "Ignored fixture"}
    ]);
    let schema = Schema::from_value(&snapshot);
    let patterns = ReadPatterns::new();

    let mut failures = Vec::new();
    for source in sources {
        let name = source
            .file_name()
            .and_then(|name| name.to_str())
            .expect("source name is UTF-8")
            .to_owned();
        let text = std::fs::read_to_string(&source).expect("UI source is readable");
        let mut variables = default_variables();
        for (index, line) in text.lines().enumerate() {
            let line_number = index + 1;
            let mut reads = Vec::new();
            for captures in patterns.get_named.captures_iter(line) {
                let getter = captures.name("getter").expect("getter capture").as_str();
                let Some(expected) = Expected::from_getter(getter) else {
                    failures.push(format!(
                        "{name}:{line_number}: unsupported GetNamed{getter}"
                    ));
                    continue;
                };
                reads.push((
                    captures
                        .name("receiver")
                        .expect("receiver capture")
                        .as_str(),
                    captures.name("key").expect("key capture").as_str(),
                    expected,
                ));
            }
            for captures in patterns.lookup.captures_iter(line) {
                reads.push((
                    captures
                        .name("receiver")
                        .expect("receiver capture")
                        .as_str(),
                    captures.name("key").expect("key capture").as_str(),
                    Expected::Any,
                ));
            }
            for (receiver, key, expected) in reads {
                let Some(base) = variables.get(receiver) else {
                    failures.push(format!(
                        "{name}:{line_number}: cannot infer the JSON path of receiver `{receiver}`"
                    ));
                    continue;
                };
                let path = child_path(base, key);
                match resolve(&schema, &path) {
                    None => failures.push(format!(
                        "{name}:{line_number}: host snapshot has no `{path}` (receiver `{receiver}`)"
                    )),
                    Some(value) if !value.accepts(&expected) => failures.push(format!(
                        "{name}:{line_number}: `{path}` is {}, frontend reads {}",
                        value.describe(),
                        expected.describe()
                    )),
                    Some(_) => {}
                }
            }
            if let Some(captures) = patterns.loop_variable.captures(line) {
                let variable = captures.name("variable").expect("loop variable");
                if let Some(path) =
                    variables.get(captures.name("array").expect("loop array").as_str())
                {
                    variables.insert(variable.as_str().to_owned(), element_path(path));
                }
            }
            if line.contains("none_of(")
                && let (Some(lambda), Some(none_of)) = (
                    patterns.lambda_variable.captures(line),
                    patterns.none_of.captures(line),
                )
                && let Some(path) =
                    variables.get(none_of.name("array").expect("array capture").as_str())
            {
                variables.insert(
                    lambda
                        .name("variable")
                        .expect("lambda variable")
                        .as_str()
                        .to_owned(),
                    element_path(path),
                );
            }
            if let Some(captures) = patterns.assignment.captures(line) {
                let variable = captures.name("variable").expect("assigned variable");
                if let Some(path) = patterns.resolve_assignment(
                    captures.name("rhs").expect("assignment rhs").as_str(),
                    &variables,
                ) {
                    variables.insert(variable.as_str().to_owned(), path);
                }
            }
        }
    }
    assert!(
        failures.is_empty(),
        "the WinUI frontend reads paths the host does not emit:\n{}",
        failures.join("\n")
    );
}

fn native_text(relative: &str) -> String {
    std::fs::read_to_string(format!("{}/ui/{relative}", env!("CARGO_MANIFEST_DIR")))
        .unwrap_or_else(|error| panic!("{relative}: {error}"))
}

fn cpp_values(source: &str, name: &str) -> Vec<String> {
    let (_, tail) = source
        .split_once(&format!("{name}{{"))
        .unwrap_or_else(|| panic!("missing C++ declaration {name}"));
    let (body, _) = tail
        .split_once('}')
        .unwrap_or_else(|| panic!("unclosed C++ declaration {name}"));
    body.split(',')
        .map(|value| {
            value
                .trim()
                .trim_start_matches('L')
                .trim_matches('"')
                .to_owned()
        })
        .collect()
}

macro_rules! assert_cpp_consts {
    ($source:expr, $prefix:literal, $($name:ident = $value:expr),+ $(,)?) => {
        $(
            assert!(
                $source.contains(&format!(
                    concat!("constexpr ", $prefix, "{} = {};"),
                    stringify!($name),
                    $value
                )),
                "native constant drift at {}",
                stringify!($name)
            );
        )+
    };
}

fn numbers<T: std::fmt::Display>(values: &[T]) -> Vec<String> {
    values.iter().map(ToString::to_string).collect()
}

fn enum_values<T>() -> Vec<String>
where
    T: clap::ValueEnum + serde::Serialize,
{
    T::value_variants()
        .iter()
        .map(|value| {
            serde_json::to_value(value)
                .expect("enum serializes")
                .as_str()
                .expect("enum serializes as a string")
                .to_owned()
        })
        .collect()
}

#[test]
fn native_protocol_constants_stay_aligned_with_rust() {
    use crate::ui::protocol as p;

    let cpp = native_text("core/HostProtocol.h");
    assert_cpp_consts!(
        &cpp,
        "ULONG_PTR ",
        StateSingle = p::STATE_SINGLE,
        RefreshDevice = p::REFRESH_DEVICE,
        DeviceReminder = p::DEVICE_REMINDER,
        PreferencePatch = p::PREFERENCE_PATCH,
        StateStart = p::STATE_START,
        StateMore = p::STATE_MORE,
        StateEnd = p::STATE_END,
        DeviceKind = p::DEVICE_KIND,
        TrayAnchor = p::TRAY_ANCHOR,
        IgnoreDevice = p::IGNORE_DEVICE,
    );
    for (name, tag) in [
        ("UiRegisterMessage", p::WM_UI_REGISTER),
        ("UiClosedMessage", p::WM_UI_CLOSED),
        ("UiPageMessage", p::WM_UI_PAGE),
    ] {
        assert!(cpp.contains(&format!(
            "constexpr UINT {name} = WM_APP + {};",
            tag - 0x8000
        )));
    }
    assert_cpp_consts!(
        &cpp,
        "WORD ",
        CommandRefresh = p::REFRESH,
        CommandExit = p::EXIT,
        CommandTestNotice = p::TEST_NOTICE,
        CommandDiagnosticsLogs = p::DIAGNOSTICS_LOGS,
        CommandDiagnosticsExport = p::DIAGNOSTICS_EXPORT,
        CommandUpdateCheck = p::UPDATE_CHECK,
        CommandUpdateDownload = p::UPDATE_DOWNLOAD,
        CommandUpdateApply = p::UPDATE_APPLY,
    );
    assert_cpp_consts!(
        &cpp,
        "std::size_t ",
        SnapshotPacketBytes = crate::agent::MAX_BYTES,
    );
    assert!(cpp.contains("constexpr std::size_t SnapshotBytes = 8 * SnapshotPacketBytes;"));
    assert_eq!(p::UI_SNAPSHOT_BYTES, 8 * crate::agent::MAX_BYTES);
    assert!(native_text("App.xaml.cpp").contains(&format!(
        "SetCurrentProcessExplicitAppUserModelID(L\"{}\");",
        crate::constants::APP_ID
    )));
}

fn xaml_combo_items(xaml: &str, name: &str) -> usize {
    let start = xaml
        .find(&format!("x:Name=\"{name}\""))
        .unwrap_or_else(|| panic!("missing XAML control {name}"));
    let open = xaml[..start]
        .rfind("<ComboBox")
        .unwrap_or_else(|| panic!("missing ComboBox for {name}"));
    let block = &xaml[open..];
    let block = &block[..block
        .find("</ComboBox>")
        .unwrap_or_else(|| panic!("unclosed ComboBox for {name}"))];
    assert!(
        !block.contains("SelectedIndex="),
        "{name} must use the host snapshot"
    );
    block.matches("<ComboBoxItem").count()
}

#[test]
fn settings_catalog_and_xaml_choices_match_rust_presets() {
    use crate::{
        i18n::Language,
        settings::{
            ALERT_THRESHOLDS, NotificationStyle, OVERLAY_DURATIONS, OverlayMonitor,
            OverlayPosition, POLL_INTERVALS, Settings, Theme,
        },
    };

    let source = native_text("core/SettingsCatalog.h");
    let xaml = native_text("MainWindow.xaml");
    let choices = [
        (
            "OverlayDurations",
            "OverlayDurationChoice",
            numbers(&OVERLAY_DURATIONS),
        ),
        (
            "AlertThresholds",
            "ThresholdChoice",
            numbers(&ALERT_THRESHOLDS),
        ),
        ("PollIntervals", "IntervalChoice", numbers(&POLL_INTERVALS)),
        (
            "NotificationStyles",
            "NotificationStyleChoice",
            enum_values::<NotificationStyle>(),
        ),
        (
            "OverlayPositions",
            "OverlayPositionChoice",
            enum_values::<OverlayPosition>(),
        ),
        (
            "OverlayMonitors",
            "OverlayMonitorChoice",
            enum_values::<OverlayMonitor>(),
        ),
        ("Languages", "LanguageChoice", enum_values::<Language>()),
        ("Themes", "ThemeChoice", enum_values::<Theme>()),
    ];
    for (catalog, control, values) in choices {
        assert_eq!(cpp_values(&source, catalog), values, "{catalog}");
        assert_eq!(xaml_combo_items(&xaml, control), values.len(), "{control}");
    }

    let defaults = Settings::default();
    assert_cpp_consts!(
        &source,
        "unsigned long ",
        DefaultDuration = defaults.notifications.duration_secs,
        DefaultInterval = defaults.interval_secs,
        DefaultThreshold = u64::from(defaults.threshold),
        DefaultTransparency = u64::from(defaults.notifications.transparency_percent),
    );
    assert_cpp_consts!(
        &source,
        "bool ",
        DefaultNotificationSound = defaults.notifications.sound,
        DefaultNotificationAfterFullscreen = defaults.notifications.after_fullscreen,
        DefaultShowBatteryPercentage = defaults.show_battery_percentage,
        DefaultCompactEnabled = defaults.compact_enabled,
        DefaultReduceMotion = defaults.reduce_motion,
        DefaultUpdateAutoCheck = defaults.updates.auto_check,
        DefaultUpdateAutoDownload = defaults.updates.auto_download,
        DefaultUpdatePreview = defaults.updates.preview,
        DefaultUpdateFollowSystemProxy = defaults.updates.follow_system_proxy,
    );
}

#[test]
fn update_state_and_snapshot_field_allowlists_are_explicit() {
    let settings = native_text("settings/SettingsPages.cpp");
    assert!(settings.contains("{L\"applying\", L\"UpdateApplying\"}"));
    assert!(include_str!("../../../locales/en-US.json").contains("\"UpdateApplying\""));

    let snapshot = super::app().state_snapshot(true);
    let root_fields = "application_version busy compact_enabled compact_expanded \
        configuration_generation demo detail detail_visible device_name devices diagnostics \
        fresh ignored_devices interval_secs kind language locale notice_error \
        notification_deferred notification_preferences number percent read_budget recent_logs \
        reduce_motion selected show_battery_percentage sort_by sort_order startup state theme \
        threshold update_preferences updates version";
    let keys = |value: &Value| -> BTreeSet<String> {
        value
            .as_object()
            .expect("JSON object")
            .keys()
            .cloned()
            .collect()
    };
    assert_eq!(
        keys(&snapshot),
        root_fields.split_whitespace().map(str::to_owned).collect()
    );

    let device_fields = "battery display_kind error_code id kind kind_settings name reader \
        reminder source state";
    for device in snapshot["devices"].as_array().expect("device array") {
        assert_eq!(
            keys(device),
            device_fields
                .split_whitespace()
                .map(str::to_owned)
                .collect()
        );
    }
}
