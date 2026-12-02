//! The per-user sign-in start entry: the `poplar-watch` value under
//! `HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Run`. Nothing else in the
//! registry is read or written.
//!
//! Whether the entry is right for the running executable is `poplar_core::autostart`'s
//! business; this module only reads, writes and removes it.

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, WIN32_ERROR};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegGetValueW, RegOpenKeyExW, RegSetValueExW,
    HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE,
    REG_SAM_FLAGS, REG_SZ, RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ,
};

use crate::Error;

/// The key Windows reads at sign-in to start the current user's programs.
const RUN_KEY: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");

/// The value this program owns under `RUN_KEY`. Task Manager's Startup tab lists the entry
/// by this name, and an existing registration is only found again under it.
const VALUE: PCWSTR = w!("poplar-watch");

/// The stored entry, or `None` when there is none.
///
/// # Errors
///
/// Returns the [`Error`] of the registry call that failed, including when the value is not
/// a string.
pub fn stored() -> Result<Option<String>, Error> {
    let Some(key) = RunKey::open(KEY_QUERY_VALUE)? else {
        return Ok(None);
    };

    key.read()
}

/// Makes `command` the entry, creating or replacing it.
///
/// # Errors
///
/// Returns the [`Error`] of the registry call that failed.
pub fn register(command: &str) -> Result<(), Error> {
    RunKey::create()?.write(command)
}

/// Removes the entry. Removing an entry that does not exist succeeds.
///
/// # Errors
///
/// Returns the [`Error`] of the registry call that failed.
pub fn unregister() -> Result<(), Error> {
    let Some(key) = RunKey::open(KEY_SET_VALUE)? else {
        return Ok(());
    };

    key.delete()
}

/// The open `Run` key, closed on drop.
struct RunKey(HKEY);

impl RunKey {
    /// Opens the key with `access`; `None` when the key does not exist.
    fn open(access: REG_SAM_FLAGS) -> Result<Option<Self>, Error> {
        let mut key = HKEY::default();

        // SAFETY: the subkey is a static NUL-terminated string, and `key` is a local the
        // call writes the opened handle to; that handle is owned by the `RunKey` below.
        let status = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, RUN_KEY, 0, access, &raw mut key) };

        if status == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }

        check(status, "RegOpenKeyExW")?;

        Ok(Some(Self(key)))
    }

    /// Opens the key for writing, creating it if a fresh profile lacks it.
    fn create() -> Result<Self, Error> {
        let mut key = HKEY::default();

        // SAFETY: the subkey is a static NUL-terminated string and the class is null; no
        // security attributes are passed; `key` is a local the call writes the handle to,
        // owned by the `RunKey` below.
        let status = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                RUN_KEY,
                0,
                PCWSTR::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE,
                None,
                &raw mut key,
                None,
            )
        };

        check(status, "RegCreateKeyExW")?;

        Ok(Self(key))
    }

    fn read(&self) -> Result<Option<String>, Error> {
        // A REG_EXPAND_SZ entry comes back expanded, as Windows runs it.
        let flags = RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ;
        let mut bytes = 0_u32;

        // SAFETY: the key is open and owned by `self`; the value name is static; with no
        // data buffer the call only writes the needed size to `bytes`, a local.
        let status = unsafe {
            RegGetValueW(
                self.0,
                PCWSTR::null(),
                VALUE,
                flags,
                None,
                None,
                Some(&raw mut bytes),
            )
        };

        if status == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }

        check(status, "RegGetValueW")?;

        let oversized = |source| Error::Oversized {
            call: "RegGetValueW",
            source,
        };

        // Never empty, so the pointer below is a real allocation.
        let length = usize::try_from(bytes)
            .map_err(oversized)?
            .div_ceil(2)
            .max(1);
        let mut units = vec![0_u16; length];

        // SAFETY: the key is open and owned by `self`; `units` is a live buffer of `bytes`
        // bytes or more, and `bytes` tells the call so. The call writes at most that many
        // bytes and then the written size to `bytes`.
        let status = unsafe {
            RegGetValueW(
                self.0,
                PCWSTR::null(),
                VALUE,
                flags,
                None,
                Some(units.as_mut_ptr().cast()),
                Some(&raw mut bytes),
            )
        };

        // A value replaced between the two calls with a longer one also lands here, as
        // ERROR_MORE_DATA; the next read sees it.
        check(status, "RegGetValueW")?;

        units.truncate(usize::try_from(bytes).map_err(oversized)? / 2);

        while units.last() == Some(&0) {
            units.pop();
        }

        // Invalid UTF-16 cannot be the path of the running exe, which is valid Unicode; the
        // replacement characters make it compare as stale, and it is then rewritten.
        Ok(Some(String::from_utf16_lossy(&units)))
    }

    fn write(&self, command: &str) -> Result<(), Error> {
        let data: Vec<u8> = command
            .encode_utf16()
            .chain([0])
            .flat_map(u16::to_le_bytes)
            .collect();

        // SAFETY: the key is open for writing and owned by `self`; the value name is static;
        // `data` is a NUL-terminated UTF-16 string the call only reads.
        let status = unsafe { RegSetValueExW(self.0, VALUE, 0, REG_SZ, Some(&data)) };

        check(status, "RegSetValueExW")
    }

    fn delete(&self) -> Result<(), Error> {
        // SAFETY: the key is open for writing and owned by `self`; the value name is static.
        let status = unsafe { RegDeleteValueW(self.0, VALUE) };

        if status == ERROR_FILE_NOT_FOUND {
            return Ok(());
        }

        check(status, "RegDeleteValueW")
    }
}

impl Drop for RunKey {
    fn drop(&mut self) {
        // SAFETY: the key was opened by `open` or `create`, is owned by `self`, and is closed
        // exactly once, here.
        let closed = unsafe { RegCloseKey(self.0) };

        // Only an invalid handle makes this fail, which ownership rules out.
        debug_assert!(closed.is_ok(), "RegCloseKey failed");
    }
}

/// Registry calls return their error instead of setting the last error.
fn check(status: WIN32_ERROR, call: &'static str) -> Result<(), Error> {
    if status.is_ok() {
        return Ok(());
    }

    Err(Error::Os {
        call,
        source: status.into(),
    })
}
