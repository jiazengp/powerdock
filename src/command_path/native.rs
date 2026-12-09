use super::*;
#[cfg(test)]
mod tests;
use crate::settings::wide;
use std::{
    mem::size_of,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::*,
    Security::{GetLengthSid, GetTokenInformation, IsValidSid, TOKEN_QUERY, TOKEN_USER, TokenUser},
    System::{Environment::ExpandEnvironmentStringsW, Registry::*, Threading::*},
    UI::WindowsAndMessaging::*,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Text {
    pub(super) text: String,
    kind: u32,
}
struct Key(HKEY);
impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: Key owns the only copy of this registry handle and closes it exactly once.
        unsafe {
            RegCloseKey(self.0);
        }
    }
}
fn key(path: &str, write: bool) -> Result<Option<Key>, String> {
    let mut handle = null_mut();
    // SAFETY: path is a NUL-terminated wide temporary that lives for the call and handle is a local.
    let result = unsafe {
        if write {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                wide(path).as_ptr(),
                0,
                null(),
                0,
                KEY_QUERY_VALUE | KEY_SET_VALUE,
                null(),
                &mut handle,
                null_mut(),
            )
        } else {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                wide(path).as_ptr(),
                0,
                KEY_QUERY_VALUE,
                &mut handle,
            )
        }
    };
    if result == ERROR_FILE_NOT_FOUND && !write {
        return Ok(None);
    }
    if result != ERROR_SUCCESS {
        return Err(format!(
            "Cannot access current-user command registration: {result}"
        ));
    }
    Ok(Some(Key(handle)))
}
fn read_value(key: Option<&Key>, name: &str) -> Result<Option<Text>, String> {
    let Some(key) = key else {
        return Ok(None);
    };
    let (mut kind, mut size) = (0, 0);
    // SAFETY: key is a live registry handle and kind/size are live locals for the probe query.
    let result = unsafe {
        RegQueryValueExW(
            key.0,
            wide(name).as_ptr(),
            null(),
            &mut kind,
            null_mut(),
            &mut size,
        )
    };
    if result == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    if result != ERROR_SUCCESS
        || !matches!(kind, REG_SZ | REG_EXPAND_SZ)
        || size > 65536
        || size % 2 != 0
    {
        return Err("Cannot safely read the current-user PATH/registration value".into());
    }
    let mut buffer = vec![0u16; size as usize / size_of::<u16>()];
    // SAFETY: key is live and buffer is allocated from the size returned by the probe query.
    let result = unsafe {
        RegQueryValueExW(
            key.0,
            wide(name).as_ptr(),
            null(),
            &mut kind,
            buffer.as_mut_ptr().cast(),
            &mut size,
        )
    };
    if result != ERROR_SUCCESS {
        return Err(format!(
            "Command registration changed during read: {result}"
        ));
    }
    if !matches!(kind, REG_SZ | REG_EXPAND_SZ) || size % 2 != 0 {
        return Err("Command registration value type changed during read".into());
    }
    buffer.truncate(size as usize / 2);
    while buffer.last() == Some(&0) {
        buffer.pop();
    }
    if buffer.contains(&0) {
        return Err("Command registration contains embedded nulls".into());
    }
    Ok(Some(Text {
        text: String::from_utf16(&buffer).map_err(|e| e.to_string())?,
        kind,
    }))
}
fn write_value(key: &Key, name: &str, value: Option<&Text>) -> Result<(), String> {
    // SAFETY: key is live and every buffer outlives its synchronous RegSetValueExW or RegDeleteValueW call.
    let result = unsafe {
        if let Some(value) = value {
            let buffer = wide(&value.text);
            RegSetValueExW(
                key.0,
                wide(name).as_ptr(),
                0,
                value.kind,
                buffer.as_ptr().cast(),
                (buffer.len() * 2) as u32,
            )
        } else {
            RegDeleteValueW(key.0, wide(name).as_ptr())
        }
    };
    if result != ERROR_SUCCESS && !(value.is_none() && result == ERROR_FILE_NOT_FOUND) {
        return Err(format!(
            "Cannot save current-user command registration: {result}"
        ));
    }
    Ok(())
}

pub(super) struct Store {
    environment: String,
    registration: String,
}
impl Store {
    pub(super) fn user() -> Self {
        Self {
            environment: "Environment".into(),
            registration: "Software\\PowerDock\\CommandPath".into(),
        }
    }
    pub(super) fn read(&self) -> Result<(Option<Text>, Registration), String> {
        let environment = key(&self.environment, false)?;
        let registration = key(&self.registration, false)?;
        let path = read_value(environment.as_ref(), "Path")?;
        let state = read_value(registration.as_ref(), "State")?
            .map(|value| serde_json::from_str(&value.text).map_err(|e| e.to_string()))
            .transpose()?
            .unwrap_or_default();
        Ok((path, state))
    }
    pub(super) fn change(&self, directory: &str, action: Action) -> Result<Status, String> {
        let (old_path, old_registration) = self.read()?;
        let previous = old_path.as_ref().map_or("", |value| value.text.as_str());
        let (next, registration) = edit(previous, &old_registration, directory, action)?;
        let path_changed = next != previous;
        if !path_changed && old_registration == registration {
            return Ok(describe(directory, previous, &registration, false));
        }
        let next_path = Text {
            text: next.clone(),
            kind: old_path.as_ref().map_or(REG_EXPAND_SZ, |value| value.kind),
        };
        let state = Text {
            text: serde_json::to_string(&registration).map_err(|e| e.to_string())?,
            kind: REG_SZ,
        };
        if (state.text.encode_utf16().count() + 1) * 2 > 65536 {
            return Err("Command registration metadata exceeds its size limit".into());
        }
        let environment = key(&self.environment, true)?.ok_or("Missing environment key")?;
        let metadata = key(&self.registration, true)?.ok_or("Missing command registration key")?;
        if read_value(Some(&environment), "Path")? != old_path {
            return Err("User PATH changed concurrently; retry the command".into());
        }
        if path_changed {
            write_value(&environment, "Path", Some(&next_path))?;
        }
        if let Err(error) = write_value(&metadata, "State", Some(&state)) {
            if path_changed {
                if read_value(Some(&environment), "Path")?.as_ref() != Some(&next_path) {
                    return Err(format!("{error}; a concurrent PATH edit was retained"));
                }
                write_value(&environment, "Path", old_path.as_ref())
                    .map_err(|rollback| format!("{error}; rollback failed: {rollback}"))?;
            }
            return Err(error);
        }
        Ok(describe(directory, &next, &registration, path_changed))
    }
}
pub(super) fn expand(value: &str) -> String {
    let buffer = wide(value);
    // SAFETY: buffer is the NUL-terminated wide input and a null output requests only the required length.
    let size = unsafe { ExpandEnvironmentStringsW(buffer.as_ptr(), null_mut(), 0) };
    if size == 0 || size > 32768 {
        return value.into();
    }
    let mut output = vec![0; size as usize];
    // SAFETY: output was allocated with the exact length the size query returned.
    if unsafe { ExpandEnvironmentStringsW(buffer.as_ptr(), output.as_mut_ptr(), size) } != size {
        return value.into();
    }
    String::from_utf16_lossy(&output[..output.len().saturating_sub(1)])
}
pub(super) fn notify() {
    struct Notice {
        environment: Vec<u16>,
        deadline: std::time::Instant,
    }
    /// # Safety
    /// context must point to an aligned, live Notice whose environment buffer
    /// remains allocated for this call and the synchronous EnumWindows traversal.
    unsafe extern "system" fn inform(window: HWND, context: LPARAM) -> i32 {
        // SAFETY: context is the Notice pointer EnumWindows passes back unchanged and Notice outlives enumeration.
        let notice = unsafe { &*(context as *const Notice) };
        let left = notice
            .deadline
            .saturating_duration_since(std::time::Instant::now());
        if left.is_zero() {
            return 0;
        }
        // SAFETY: notice outlives this synchronous call and environment remains allocated.
        unsafe {
            SendMessageTimeoutW(
                window,
                WM_SETTINGCHANGE,
                0,
                notice.environment.as_ptr() as isize,
                SMTO_ABORTIFHUNG,
                left.as_millis().clamp(1, 100) as u32,
                null_mut(),
            );
        }
        1
    }
    let mut notice = Notice {
        environment: wide("Environment"),
        deadline: std::time::Instant::now() + std::time::Duration::from_secs(2),
    };
    let context = (&mut notice as *mut Notice) as LPARAM;
    // Notify the shell first; slow windows cannot multiply the installer hook's deadline.
    // SAFETY: notice lives until EnumWindows returns and every HWND comes from the enumerator.
    unsafe {
        let shell = GetShellWindow();
        if !shell.is_null() {
            inform(shell, context);
        }
        EnumWindows(Some(inform), context);
    }
}
fn user_lock_name() -> Result<String, String> {
    let mut token = null_mut();
    // SAFETY: GetCurrentProcess returns a pseudo-handle that is always valid and token is a live local.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
        return Err("Cannot read the current-user identity for command registration".into());
    }
    let result = (|| {
        let mut size = 0;
        // SAFETY: token is the handle opened above and this size-only query writes no buffer.
        unsafe {
            GetTokenInformation(token, TokenUser, null_mut(), 0, &mut size);
        }
        if size < size_of::<TOKEN_USER>() as u32 || size > 65536 {
            return Err("Invalid current-user token information".into());
        }
        let mut buffer = vec![0usize; (size as usize).div_ceil(size_of::<usize>())];
        // SAFETY: buffer is allocated to at least the size returned by the first query.
        if unsafe {
            GetTokenInformation(
                token,
                TokenUser,
                buffer.as_mut_ptr().cast(),
                size,
                &mut size,
            )
        } == 0
        {
            return Err("Cannot read the current-user token information".into());
        }
        // SAFETY: GetTokenInformation succeeded and wrote a TOKEN_USER into the aligned buffer.
        let info = unsafe { &*buffer.as_ptr().cast::<TOKEN_USER>() };
        // SAFETY: info.User.Sid comes from the successful TokenUser query above.
        if unsafe { IsValidSid(info.User.Sid) } == 0 {
            return Err("Invalid current-user SID".into());
        }
        // SAFETY: GetLengthSid bounds the SID bytes inside the same allocation.
        let bytes = unsafe {
            std::slice::from_raw_parts(
                info.User.Sid.cast::<u8>(),
                GetLengthSid(info.User.Sid) as usize,
            )
        };
        let suffix: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
        Ok(format!("Global\\PowerDock.CommandPath.{suffix}"))
    })();
    // SAFETY: token is closed once here on every path after being captured by the closure.
    unsafe {
        CloseHandle(token);
    }
    result
}

pub(super) struct Lock(HANDLE);
impl Lock {
    pub(super) fn acquire() -> Result<Self, String> {
        let name = user_lock_name()?;
        // SAFETY: the wide mutex name is a temporary that lives for the call.
        let handle = unsafe { CreateMutexW(null(), 0, wide(name).as_ptr()) };
        if handle.is_null() {
            return Err("Cannot lock current-user command registration".into());
        }
        // SAFETY: handle is the live mutex returned by CreateMutexW.
        let result = unsafe { WaitForSingleObject(handle, 5000) };
        if !matches!(result, WAIT_OBJECT_0 | WAIT_ABANDONED) {
            // SAFETY: closes the mutex once on the failure path before returning.
            unsafe {
                CloseHandle(handle);
            }
            return Err("Command registration is busy; retry shortly".into());
        }
        Ok(Self(handle))
    }
}
impl Drop for Lock {
    fn drop(&mut self) {
        // SAFETY: Lock owns the mutex handle acquired in acquire and releases/closes it once.
        unsafe {
            ReleaseMutex(self.0);
            CloseHandle(self.0);
        }
    }
}
