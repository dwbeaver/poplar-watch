//! Finds, reads and writes `config.toml` next to the executable. What the text means and
//! what a menu choice changes in it is `poplar_core`'s business; this module only moves the
//! text between the disk and those rules.

use std::fmt;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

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

    replace(&path, text.as_bytes()).map_err(SaveError::Write)
}

/// Replaces the contents of `path` with `contents` without ever leaving it empty or half
/// written: the text goes to a temporary file in the same folder, which is then renamed over
/// `path` (on Windows the rename replaces the old file). On failure `path` is as it was and
/// the temporary file is removed.
fn replace(path: &Path, contents: &[u8]) -> io::Result<()> {
    let mut temporary = path.as_os_str().to_owned();
    temporary.push(".tmp");
    let temporary = PathBuf::from(temporary);

    let replaced = write_synced(&temporary, contents).and_then(|()| fs::rename(&temporary, path));

    if replaced.is_err() {
        // The first failure is the one worth reporting. A temporary file that cannot be
        // removed either was never created or is overwritten by the next save.
        #[expect(
            clippy::let_underscore_must_use,
            reason = "the save error is reported instead"
        )]
        let _ = fs::remove_file(&temporary);
    }

    replaced
}

/// Writes `contents` to a new or truncated file at `path` and waits until it is on disk, so
/// the rename that follows cannot expose text that is still only in the cache.
fn write_synced(path: &Path, contents: &[u8]) -> io::Result<()> {
    let mut file = File::create(path)?;
    file.write_all(contents)?;

    file.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An empty folder of its own under the system temp folder, removed on drop.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> io::Result<Self> {
            let folder = std::env::temp_dir()
                .join(format!("poplar-watch-test-{}-{name}", std::process::id()));

            fs::create_dir_all(&folder)?;

            Ok(Self(folder))
        }

        fn entries(&self) -> io::Result<Vec<String>> {
            let mut names = fs::read_dir(&self.0)?
                .map(|entry| entry.map(|entry| entry.file_name().to_string_lossy().into_owned()))
                .collect::<io::Result<Vec<_>>>()?;

            names.sort();

            Ok(names)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            #[expect(
                clippy::let_underscore_must_use,
                reason = "a leftover test folder in the temp folder harms nothing"
            )]
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn set_read_only(path: &Path, read_only: bool) -> io::Result<()> {
        let mut permissions = fs::metadata(path)?.permissions();
        permissions.set_readonly(read_only);

        fs::set_permissions(path, permissions)
    }

    #[test]
    fn replacing_swaps_the_contents_and_leaves_no_temporary_file() -> io::Result<()> {
        let scratch = Scratch::new("replace")?;
        let path = scratch.0.join(FILE_NAME);
        fs::write(
            &path,
            "margin_x = 1.0
",
        )?;

        replace(
            &path,
            b"margin_x = 2.0
",
        )?;

        assert_eq!(
            fs::read_to_string(&path)?,
            "margin_x = 2.0
"
        );
        assert_eq!(scratch.entries()?, [FILE_NAME]);

        Ok(())
    }

    #[test]
    fn replacing_creates_a_missing_file() -> io::Result<()> {
        let scratch = Scratch::new("create")?;
        let path = scratch.0.join(FILE_NAME);

        replace(
            &path,
            b"anchor = \"top-left\"
",
        )?;

        assert_eq!(
            fs::read_to_string(&path)?,
            "anchor = \"top-left\"
"
        );
        assert_eq!(scratch.entries()?, [FILE_NAME]);

        Ok(())
    }

    #[test]
    fn a_read_only_file_fails_and_is_left_as_it_was() -> io::Result<()> {
        let scratch = Scratch::new("read-only")?;
        let path = scratch.0.join(FILE_NAME);
        fs::write(
            &path,
            "margin_x = 1.0
",
        )?;
        set_read_only(&path, true)?;

        let replaced = replace(
            &path,
            b"margin_x = 2.0
",
        );
        let kept = fs::read_to_string(&path)?;
        let entries = scratch.entries()?;

        // Writable again so the folder can be removed.
        set_read_only(&path, false)?;

        assert_eq!(
            replaced.map_err(|error| error.kind()),
            Err(io::ErrorKind::PermissionDenied)
        );
        assert_eq!(
            kept,
            "margin_x = 1.0
"
        );
        assert_eq!(entries, [FILE_NAME]);

        Ok(())
    }
}
