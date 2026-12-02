//! Finds, reads and writes `config.toml` next to the executable. What the text means and
//! what a menu choice changes in it is `poplar_core`'s business; this module only moves the
//! text between the disk and those rules.

use std::fmt;
use std::path::PathBuf;

use poplar_core::config::{Config, ConfigError, FILE_NAME};
use poplar_core::settings::Choice;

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
    let path = path()?;

    match std::fs::read_to_string(&path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(source) => Err(LoadError::Read { path, source }),
    }
}

fn path() -> Result<PathBuf, LoadError> {
    let exe = std::env::current_exe().map_err(LoadError::Locate)?;

    Ok(exe.with_file_name(FILE_NAME))
}

/// Why a menu choice was not saved to `config.toml`. The choice is in effect regardless.
#[derive(Debug)]
pub(crate) enum SaveError {
    /// The current file could not be found or read, or does not parse; it is left as it is.
    Load(LoadError),
    /// The new text could not be written, for example to a read-only folder or file.
    Write(std::io::Error),
}

impl fmt::Display for SaveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Load(problem) => write!(f, "setting not saved: {problem}"),
            Self::Write(source) => write!(f, "cannot save {FILE_NAME}: {source}"),
        }
    }
}

impl std::error::Error for SaveError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Load(problem) => Some(problem),
            Self::Write(source) => Some(source),
        }
    }
}

/// Saves `choice` to `config.toml`, creating the file if there is none. Only the keys the
/// choice sets change; everything else in the file stays as written.
pub(crate) fn save(choice: Choice) -> Result<(), SaveError> {
    let current = read().map_err(SaveError::Load)?.unwrap_or_default();

    let text = choice
        .saved_text(&current)
        .map_err(|problem| SaveError::Load(LoadError::Parse(problem)))?;

    let path = path().map_err(SaveError::Load)?;

    std::fs::write(path, text).map_err(SaveError::Write)
}
