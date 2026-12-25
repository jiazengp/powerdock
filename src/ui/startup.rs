//! Login-startup registration, independent of device and presentation state.
use super::*;

pub(super) fn startup_enabled() -> bool {
    // SAFETY: the registry path and value names are temporary wide strings and only sizes are queried.
    unsafe {
        let mut size = 0;
        RegGetValueW(
            HKEY_CURRENT_USER,
            wide("Software\\Microsoft\\Windows\\CurrentVersion\\Run").as_ptr(),
            wide("PowerDock").as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            null_mut(),
            &mut size,
        ) == ERROR_SUCCESS
    }
}
pub(super) fn set_startup(enabled: bool) -> Result<(), String> {
    // SAFETY: key is a local opened here and closed before returning, and value buffers are locals.
    unsafe {
        let mut key = null_mut();
        let result = RegCreateKeyExW(
            HKEY_CURRENT_USER,
            wide("Software\\Microsoft\\Windows\\CurrentVersion\\Run").as_ptr(),
            0,
            null(),
            0,
            KEY_SET_VALUE,
            null(),
            &mut key,
            null_mut(),
        );
        if result != ERROR_SUCCESS {
            return Err(rust_i18n::t!("StartupSetFailed", result = result).into_owned());
        }
        let result = if enabled {
            let text = wide(format!("\"{}\"", updates::launcher_path().display()));
            RegSetValueExW(
                key,
                wide("PowerDock").as_ptr(),
                0,
                REG_SZ,
                text.as_ptr().cast(),
                (text.len() * 2) as u32,
            )
        } else {
            RegDeleteValueW(key, wide("PowerDock").as_ptr())
        };
        let success = result == ERROR_SUCCESS || (!enabled && result == ERROR_FILE_NOT_FOUND);
        RegCloseKey(key);
        if success {
            Ok(())
        } else {
            Err(rust_i18n::t!("StartupSaveFailed", error = result).into_owned())
        }
    }
}
