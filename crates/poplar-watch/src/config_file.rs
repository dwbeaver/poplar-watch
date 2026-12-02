//! Finds and reads `config.toml` next to the executable. What the text means is
//! `poplar_core::config`'s business; this module only gets the text off the disk.

use std::fmt;
use std::path::PathBuf;

use poplar_core::config::{Config, ConfigError, FILE_NAME};

/// Why `config.toml` is not in effect.
#[derive(Debug)]
pub(crate) enum LoadError {
    /// The executable's directory could not be found.
    Locate(std::io::Error),
    /// The file exists but could not be read.
    Read {
        path: PathBuf,
        source: std::io::Error,
    },
    /// The file was read, and its contents were rejected.
    Parse(ConfigError),
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Locate(source) => write!(f, "cannot locate {FILE_NAME}: {source}"),
            Self::Read { path, source } => write!(f, "cannot read {}: {source}", path.display()),
            Self::Parse(problem) => problem.fmt(f),
        }
    }
}

impl std::error::Error for LoadError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Locate(source) | Self::Read { source, .. } => Some(source),
            Self::Parse(problem) => Some(problem),
        }
    }
}

/// The settings in effect, and why the file was not used if it was not.
#[derive(Debug)]
pub(crate) struct Loaded {
    pub(crate) config: Config,
    pub(crate) problem: Option<LoadError>,
}

/// Loads `config.toml` from the executable's directory.
///
/// A missing file means defaults. A file that cannot be read or parsed also means defaults,
/// and the problem comes back so the user can be told.
pub(crate) fn load() -> Loaded {
    match try_load() {
        Ok(config) => Loaded {
            config,
            problem: None,
        },
        Err(problem) => Loaded {
            config: Config::default(),
            problem: Some(problem),
        },
    }
}

fn try_load() -> Result<Config, LoadError> {
    let Some(text) = read()? else {
        return Ok(Config::default());
    };

    Config::parse(&text).map_err(LoadError::Parse)
}

/// The file's text, or `None` when there is no file.
fn read() -> Result<Option<String>, LoadError> {
    let exe = std::env::current_exe().map_err(LoadError::Locate)?;
    let path = exe.with_file_name(FILE_NAME);

    match std::fs::read_to_string(&path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(source) => Err(LoadError::Read { path, source }),
    }
}
