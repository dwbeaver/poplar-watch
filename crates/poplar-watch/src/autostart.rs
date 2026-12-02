//! "Start with Windows": finds the running executable, compares it with the sign-in entry,
//! and changes the entry when the tray menu asks or when the file it starts is gone.

use std::fmt;
use std::path::{Path, PathBuf};

use poplar_core::autostart::{command, target, Registration};
use poplar_win32::autostart::{register, stored, unregister};

/// Why the sign-in entry could not be checked or changed.
#[derive(Debug)]
pub(crate) enum Error {
    /// The running executable's path could not be found.
    Locate(std::io::Error),
    /// The executable's path is not valid Unicode, so it cannot be compared or stored.
    NotUnicode(PathBuf),
    /// Reading or writing the registry failed.
    Registry(poplar_win32::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Locate(source) => write!(f, "cannot locate the executable: {source}"),
            Self::NotUnicode(path) => {
                write!(f, "executable path is not Unicode: {}", path.display())
            }
            Self::Registry(source) => write!(f, "start with Windows: {source}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Locate(source) => Some(source),
            Self::Registry(source) => Some(source),
            Self::NotUnicode(_) => None,
        }
    }
}

/// Whether the entry starts this executable at sign-in, which is what the tray menu's check
/// mark shows. An entry for another copy that is still on disk leaves the mark off: the item
/// means "this copy starts with Windows", so choosing it registers this copy in that one's
/// place, and choosing it again removes the entry.
///
/// Read from the registry each time, since the entry can be removed elsewhere (Task
/// Manager's Startup tab, for one).
pub(crate) fn is_current() -> Result<bool, Error> {
    let found = Found::read()?;

    Ok(found.registration == Registration::Current)
}

/// Points an entry whose file no longer exists (a moved, renamed or deleted exe) at this
/// one. An entry for another copy that is still on disk is left alone, and a missing entry
/// stays missing: the user never asked for one.
pub(crate) fn repair() -> Result<(), Error> {
    let found = Found::read()?;

    match found.registration {
        Registration::Stale => found.register(),
        Registration::Absent | Registration::Current | Registration::Elsewhere => Ok(()),
    }
}

/// Flips the menu item as [`is_current`] shows it: removes the entry when it starts this
/// executable, and otherwise registers this executable, replacing any entry there.
pub(crate) fn toggle() -> Result<(), Error> {
    let found = Found::read()?;

    match found.registration {
        Registration::Current => unregister().map_err(Error::Registry),
        Registration::Absent | Registration::Elsewhere | Registration::Stale => found.register(),
    }
}

/// The running executable and how the stored entry relates to it.
struct Found {
    exe: String,
    registration: Registration,
}

impl Found {
    fn read() -> Result<Self, Error> {
        let exe = std::env::current_exe().map_err(Error::Locate)?;

        let exe = exe
            .into_os_string()
            .into_string()
            .map_err(|path| Error::NotUnicode(path.into()))?;

        let stored = stored().map_err(Error::Registry)?;

        // When existence cannot be told (access denied, for one), the file counts as there,
        // so an entry is never taken over on a guess.
        let target_exists = stored
            .as_deref()
            .is_some_and(|stored| Path::new(target(stored)).try_exists().unwrap_or(true));

        let registration = Registration::of(stored.as_deref(), &exe, target_exists);

        Ok(Self { exe, registration })
    }

    fn register(&self) -> Result<(), Error> {
        register(&command(&self.exe)).map_err(Error::Registry)
    }
}
