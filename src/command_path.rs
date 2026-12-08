//! Current-user command discovery, independent of the running monitor.
mod native;
#[cfg(test)]
mod tests;

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Registration {
    owned_directory: Option<String>,
    #[serde(default)]
    appended_separator: bool,
    disabled: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    Install,
    Remove,
    Automatic,
    Uninstall,
}

#[derive(Serialize)]
pub(crate) struct Status {
    scope: &'static str,
    directory: String,
    registered: bool,
    managed: bool,
    automatic_enabled: bool,
    changed: bool,
    restart_terminal: bool,
}

fn directory() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    exe.parent()
        .map(Path::to_path_buf)
        .ok_or_else(|| "Executable directory is unavailable".into())
}
fn normalized(path: &str) -> String {
    let path = path.trim();
    let path = path
        .strip_prefix('"')
        .and_then(|p| p.strip_suffix('"'))
        .unwrap_or(path);
    let path = native::expand(path).replace('/', "\\");
    if path.len() > 3 {
        path.trim_end_matches('\\').to_lowercase()
    } else {
        path.to_lowercase()
    }
}
fn contains(path: &str, directory: &str) -> bool {
    let directory = normalized(directory);
    path.split(';')
        .any(|entry| !entry.trim().is_empty() && normalized(entry) == directory)
}
fn remove_entry(path: &str, directory: &str) -> String {
    let directory = normalized(directory);
    path.split(';')
        .filter(|entry| normalized(entry) != directory)
        .collect::<Vec<_>>()
        .join(";")
}
fn remove_owned(path: &str, registration: &Registration, owned: &str) -> String {
    if !registration.appended_separator
        && let Some((prefix, last)) = path.rsplit_once(';')
        && normalized(last) == normalized(owned)
    {
        return format!("{prefix};");
    }
    remove_entry(path, owned)
}
fn edit(
    path: &str,
    current: &Registration,
    directory: &str,
    action: Action,
) -> Result<(String, Registration), String> {
    if directory.is_empty()
        || directory.contains([';', '%', '"', '\0'])
        || !Path::new(directory).is_absolute()
    {
        return Err(
            "The executable directory cannot be represented as a literal PATH entry".into(),
        );
    }
    let mut next = current.clone();
    let mut value = path.to_owned();
    match action {
        Action::Automatic
            if current.disabled
                || current
                    .owned_directory
                    .as_ref()
                    .is_some_and(|owned| normalized(owned) != normalized(directory)) => {}
        Action::Automatic | Action::Install => {
            if let Some(owned) = &current.owned_directory
                && normalized(owned) != normalized(directory)
            {
                value = remove_owned(&value, current, owned);
                next.owned_directory = None;
                next.appended_separator = false;
            }
            if !contains(&value, directory) {
                next.appended_separator = !value.is_empty() && !value.ends_with(';');
                if next.appended_separator {
                    value.push(';');
                }
                value.push_str(directory);
                next.owned_directory = Some(directory.into());
            }
            next.disabled = false;
        }
        Action::Remove | Action::Uninstall => {
            if let Some(owned) = &current.owned_directory
                && (action == Action::Remove || normalized(owned) == normalized(directory))
            {
                value = remove_owned(&value, current, owned);
                next.owned_directory = None;
                next.appended_separator = false;
            }
            if action == Action::Remove {
                next.disabled = true;
            }
        }
    }
    if value.encode_utf16().count() >= 32767 {
        return Err("User PATH exceeds the Windows environment variable limit".into());
    }
    Ok((value, next))
}
pub(crate) fn status() -> Result<Status, String> {
    let directory = directory()?.to_string_lossy().into_owned();
    let (path, registration) = native::Store::user().read()?;
    Ok(describe(
        &directory,
        path.as_ref().map_or("", |v| &v.text),
        &registration,
        false,
    ))
}
fn describe(directory: &str, path: &str, registration: &Registration, changed: bool) -> Status {
    Status {
        scope: "current_user",
        directory: directory.into(),
        registered: contains(path, directory),
        managed: registration
            .owned_directory
            .as_ref()
            .is_some_and(|owned| normalized(owned) == normalized(directory)),
        automatic_enabled: !registration.disabled,
        changed,
        restart_terminal: changed,
    }
}
pub(crate) fn change(action: Action) -> Result<Status, String> {
    let lock = native::Lock::acquire()?;
    let directory = directory()?.to_string_lossy().into_owned();
    let status = native::Store::user().change(&directory, action)?;
    drop(lock);
    if status.changed {
        native::notify();
    }
    Ok(status)
}
/// Installer hooks only. Portable/development binaries do not modify PATH automatically.
pub(crate) fn lifecycle(action: Action) {
    let result = (|| {
        let locator = velopack::locator::auto_locate_app_manifest(
            velopack::locator::LocationContext::FromCurrentExe,
        )
        .map_err(|e| e.to_string())?;
        if locator.get_is_portable() || locator.get_manifest_id() != "PowerDock" {
            return Ok(());
        }
        change(action).map(|_| ())
    })();
    if let Err(error) = result {
        crate::diagnostics::error(
            "command_path_registration_failed",
            serde_json::json!({"error":error}),
        );
    }
}
