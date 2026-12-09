//! Guards the JSON contract between the Rust host and the C++ WinUI frontend.
//!
//! The frontend reads keys with `GetNamed*`, which returns a default value for a
//! missing key instead of failing. That silence is exactly what makes a renamed
//! Rust field ship as a stale UI. This test extracts the receiver and key of
//! every native read, resolves the receiver to its JSON path, and checks both
//! the path and the value type against what the host emits.

use std::collections::{BTreeMap, HashMap};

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
fn frontend_contract_includes_nested_sources_and_shared_headers() {
    let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("ui");
    let sources = ui_sources();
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
    assert!(
        sources
            .iter()
            .all(|source| !source.starts_with(directory.join("smoke")))
    );
}

#[test]
fn frontend_json_reads_match_the_host_paths_and_types() {
    let app = super::app();
    let mut snapshot = app.state_snapshot(true);
    snapshot["recent_logs"] = crate::diagnostics::tests_support::recent_contract_records();
    snapshot["ignored_devices"] = serde_json::json!([
        {"id": "ignored-fixture", "name": "Ignored fixture"}
    ]);
    let schema = Schema::from_value(&snapshot);
    let patterns = ReadPatterns::new();

    let mut failures = Vec::new();
    for source in ui_sources() {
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
