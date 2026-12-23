use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, WIN32_ERROR};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegGetValueW, RegOpenKeyExW, RegSetValueExW,
    HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE,
    REG_SAM_FLAGS, REG_SZ, RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ,
};

use crate::Error;

const RUN_KEY: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");

const VALUE: PCWSTR = w!("poplar-watch");

pub fn stored() -> Result<Option<String>, Error> {
    let Some(key) = RunKey::open(KEY_QUERY_VALUE)? else {
        return Ok(None);
    };

    key.read()
}

pub fn register(command: &str) -> Result<(), Error> {
    RunKey::create()?.write(command)
}

pub fn unregister() -> Result<(), Error> {
    let Some(key) = RunKey::open(KEY_SET_VALUE)? else {
        return Ok(());
    };

    key.delete()
}

struct RunKey(HKEY);

impl RunKey {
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

        check(status, "RegGetValueW")?;

        units.truncate(usize::try_from(bytes).map_err(oversized)? / 2);

        while units.last() == Some(&0) {
            units.pop();
        }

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

        debug_assert!(closed.is_ok(), "RegCloseKey failed");
    }
}

fn check(status: WIN32_ERROR, call: &'static str) -> Result<(), Error> {
    if status.is_ok() {
        return Ok(());
    }

    Err(Error::Os {
        call,
        source: status.into(),
    })
}
