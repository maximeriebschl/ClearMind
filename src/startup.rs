//! Optional Windows autostart via the per-user `Run` registry key:
//! `HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Run`.
//!
//! No service, no scheduled task and no administrator rights are involved.

use std::fmt;
use std::io;
use std::ptr;

use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
    HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_SZ, REG_VALUE_TYPE,
};

use crate::platform::win32::to_wide;

pub const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
/// Name of the registry value created by ClearMind.
pub const VALUE_NAME: &str = "ClearMind";

#[derive(Debug)]
pub enum StartupError {
    CurrentExe(io::Error),
    Registry(u32),
}

impl fmt::Display for StartupError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CurrentExe(err) => write!(f, "Aktueller Programmpfad nicht ermittelbar: {err}"),
            Self::Registry(code) => write!(f, "Registryzugriff fehlgeschlagen (Fehlercode {code})"),
        }
    }
}

impl std::error::Error for StartupError {}

/// Command line stored in the `Run` value: the quoted path of the running
/// executable.
pub fn current_command() -> Result<String, StartupError> {
    let exe = std::env::current_exe().map_err(StartupError::CurrentExe)?;
    Ok(format!("\"{}\"", exe.display()))
}

/// Opens the `Run` key for reading and writing (creates it if missing, which
/// normally does not happen on a healthy system).
fn open_run_key() -> Result<HKEY, StartupError> {
    let subkey = to_wide(RUN_KEY);
    let mut key: HKEY = ptr::null_mut();
    // SAFETY: `subkey` is a valid NUL-terminated UTF-16 string; `key` is a live
    // out-pointer. The returned handle is closed by the caller.
    let status = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            ptr::null(),
            0,
            KEY_QUERY_VALUE | KEY_SET_VALUE,
            ptr::null(),
            &mut key,
            ptr::null_mut(),
        )
    };
    if status != ERROR_SUCCESS {
        return Err(StartupError::Registry(status));
    }
    Ok(key)
}

fn close_key(key: HKEY) {
    // SAFETY: `key` was opened by `open_run_key`/`query_value` and is closed
    // exactly once.
    unsafe {
        RegCloseKey(key);
    }
}

/// Reads the raw bytes of the `ClearMind` value. `Ok(None)` when absent.
fn query_value() -> Result<Option<Vec<u8>>, StartupError> {
    let subkey = to_wide(RUN_KEY);
    let value_name = to_wide(VALUE_NAME);
    let mut key: HKEY = ptr::null_mut();
    // SAFETY: valid NUL-terminated strings and a live out-pointer; the handle
    // is closed before returning.
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            KEY_QUERY_VALUE,
            &mut key,
        )
    };
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    if status != ERROR_SUCCESS {
        return Err(StartupError::Registry(status));
    }

    let mut value_type: REG_VALUE_TYPE = 0;
    let mut size: u32 = 0;
    // SAFETY: first call passes a null data pointer to query the required
    // size of the existing value on a valid open key.
    let status = unsafe {
        RegQueryValueExW(
            key,
            value_name.as_ptr(),
            ptr::null(),
            &mut value_type,
            ptr::null_mut(),
            &mut size,
        )
    };
    if status == ERROR_FILE_NOT_FOUND {
        close_key(key);
        return Ok(None);
    }
    if status != ERROR_SUCCESS {
        close_key(key);
        return Err(StartupError::Registry(status));
    }

    let mut data = vec![0u8; size as usize];
    // SAFETY: `data` is sized according to the previous query; the key is
    // still open and closed below in every path.
    let status = unsafe {
        RegQueryValueExW(
            key,
            value_name.as_ptr(),
            ptr::null(),
            &mut value_type,
            data.as_mut_ptr(),
            &mut size,
        )
    };
    close_key(key);
    if status != ERROR_SUCCESS {
        return Err(StartupError::Registry(status));
    }
    if value_type != REG_SZ {
        return Ok(Some(Vec::new()));
    }
    data.truncate(size as usize);
    Ok(Some(data))
}

/// Current registered command line, if any.
pub fn registered_command() -> Result<Option<String>, StartupError> {
    let Some(bytes) = query_value()? else {
        return Ok(None);
    };
    let wide: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .take_while(|unit| *unit != 0)
        .collect();
    Ok(Some(String::from_utf16_lossy(&wide)))
}

/// True when a `ClearMind` autostart entry exists.
pub fn is_enabled() -> Result<bool, StartupError> {
    Ok(registered_command()?.is_some())
}

/// Writes the autostart entry for the current executable.
pub fn enable() -> Result<(), StartupError> {
    let command = current_command()?;
    let wide = to_wide(&command);
    let value_name = to_wide(VALUE_NAME);
    let key = open_run_key()?;
    // SAFETY: `key` is a valid open key, `value_name` is NUL-terminated and
    // `wide` is a live UTF-16 buffer whose byte length is passed correctly
    // (including the terminating NUL).
    let status = unsafe {
        RegSetValueExW(
            key,
            value_name.as_ptr(),
            0,
            REG_SZ,
            wide.as_ptr() as *const u8,
            (wide.len() * std::mem::size_of::<u16>()) as u32,
        )
    };
    close_key(key);
    if status != ERROR_SUCCESS {
        return Err(StartupError::Registry(status));
    }
    Ok(())
}

/// Removes the autostart entry. Removing an absent entry is not an error.
pub fn disable() -> Result<(), StartupError> {
    let subkey = to_wide(RUN_KEY);
    let value_name = to_wide(VALUE_NAME);
    let mut key: HKEY = ptr::null_mut();
    // SAFETY: `subkey` is a valid NUL-terminated string and `key` a live
    // out-pointer. The key is only opened when it exists.
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            KEY_SET_VALUE,
            &mut key,
        )
    };
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(());
    }
    if status != ERROR_SUCCESS {
        return Err(StartupError::Registry(status));
    }
    // SAFETY: `key` is open for KEY_SET_VALUE and `value_name` is
    // NUL-terminated.
    let status = unsafe { RegDeleteValueW(key, value_name.as_ptr()) };
    close_key(key);
    if status == ERROR_SUCCESS || status == ERROR_FILE_NOT_FOUND {
        Ok(())
    } else {
        Err(StartupError::Registry(status))
    }
}

/// Reconciles the registry with the configured flag. Writes only when the
/// stored command differs, so startup does not cause unnecessary registry
/// writes.
pub fn sync(enabled: bool) -> Result<(), StartupError> {
    if enabled {
        let wanted = current_command()?;
        if registered_command()?.as_deref() == Some(wanted.as_str()) {
            return Ok(());
        }
        enable()
    } else {
        if is_enabled()? {
            disable()?;
        }
        Ok(())
    }
}
