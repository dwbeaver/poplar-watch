use std::fmt;
use std::path::{Path, PathBuf};

use poplar_core::autostart::{command, target, Registration};
use poplar_win32::autostart::{register, stored, unregister};

#[derive(Debug)]
pub(crate) enum Error {
    Locate(std::io::Error),
    NotUnicode(PathBuf),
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

pub(crate) fn is_current() -> Result<bool, Error> {
    let found = Found::read()?;

    Ok(found.registration == Registration::Current)
}

pub(crate) fn repair() -> Result<(), Error> {
    let found = Found::read()?;

    match found.registration {
        Registration::Stale => found.register(),
        Registration::Absent | Registration::Current | Registration::Elsewhere => Ok(()),
    }
}

pub(crate) fn toggle() -> Result<(), Error> {
    let found = Found::read()?;

    match found.registration {
        Registration::Current => unregister().map_err(Error::Registry),
        Registration::Absent | Registration::Elsewhere | Registration::Stale => found.register(),
    }
}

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
