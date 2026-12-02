//! "Start with Windows": finds the running executable, compares it with the sign-in entry,
//! and changes the entry when the tray menu asks or when the exe has moved since it was
//! registered.

use std::fmt;
use std::path::PathBuf;

use poplar_core::autostart::{command, Registration};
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

/// Whether the entry starts this executable at sign-in. Read from the registry each time,
/// since the entry can be removed elsewhere (Task Manager's Startup tab, for one).
pub(crate) fn is_current() -> Result<bool, Error> {
    let found = Found::read()?;

    Ok(found.registration == Registration::Current)
}

/// Points an entry left behind by a moved or renamed exe at this one. A missing entry stays
/// missing: the user never asked for one.
pub(crate) fn repair() -> Result<(), Error> {
    let found = Found::read()?;

    match found.registration {
        Registration::Stale => found.register(),
        Registration::Absent | Registration::Current => Ok(()),
    }
}

/// Removes the entry if it starts this executable, and otherwise makes it do so.
pub(crate) fn toggle() -> Result<(), Error> {
    let found = Found::read()?;

    match found.registration {
        Registration::Current => unregister().map_err(Error::Registry),
        Registration::Absent | Registration::Stale => found.register(),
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
        let registration = Registration::of(stored.as_deref(), &exe);

        Ok(Self { exe, registration })
    }

    fn register(&self) -> Result<(), Error> {
        register(&command(&self.exe)).map_err(Error::Registry)
    }
}
