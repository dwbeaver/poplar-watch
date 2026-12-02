//! Starting with Windows: what the per-user `Run` entry should hold for the running
//! executable, and whether the entry found there is that, another copy, a file that is gone,
//! or nothing.

/// How the stored `Run` entry relates to the executable that is running now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Registration {
    /// There is no entry.
    Absent,
    /// The entry starts this executable.
    Current,
    /// The entry starts some other file that is still on disk, such as the installed copy
    /// while a second copy runs from Downloads. It is left alone: running a copy must not
    /// take sign-in start away from the one the user registered.
    Elsewhere,
    /// The entry starts a file that no longer exists: the exe was moved, renamed or deleted
    /// since it was registered. Sign-in start would fail.
    Stale,
}

impl Registration {
    /// Compares the stored entry, if any, with the path of the running executable.
    /// `target_exists` says whether the file the entry starts, as [`target`] reads it, is on
    /// disk.
    ///
    /// Windows paths are case-insensitive, and the entry is a command line, so one pair of
    /// surrounding quotes and surrounding whitespace do not count. Anything else, such as
    /// arguments after the path, means the entry is not this executable's.
    #[must_use]
    pub fn of(stored: Option<&str>, exe: &str, target_exists: bool) -> Self {
        let Some(stored) = stored else {
            return Self::Absent;
        };

        if same_path(unquote(stored), exe) {
            Self::Current
        } else if target_exists {
            Self::Elsewhere
        } else {
            Self::Stale
        }
    }
}

/// The entry that starts `exe`: its path in double quotes, so a path with spaces is not
/// split into a program and arguments.
#[must_use]
pub fn command(exe: &str) -> String {
    format!("\"{exe}\"")
}

/// The file a stored entry starts: the quoted part of a command line that begins with a
/// quote, and otherwise the whole entry, without surrounding whitespace.
#[must_use]
pub fn target(stored: &str) -> &str {
    let stored = stored.trim();

    match stored.strip_prefix('"') {
        Some(quoted) => quoted.split('"').next().unwrap_or(quoted),
        None => stored,
    }
}

/// `text` without surrounding whitespace and without one pair of surrounding quotes.
fn unquote(text: &str) -> &str {
    let text = text.trim();

    text.strip_prefix('"')
        .and_then(|inner| inner.strip_suffix('"'))
        .unwrap_or(text)
}

fn same_path(left: &str, right: &str) -> bool {
    let fold = |text: &str| {
        text.chars()
            .flat_map(char::to_lowercase)
            .collect::<String>()
    };

    fold(left) == fold(right)
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXE: &str = r"C:\Program Files\Poplar\poplar-watch.exe";

    /// The registration of `stored` for `EXE` when the file it names is gone, so anything
    /// that is not this exe reads as `Stale`.
    fn gone(stored: &str) -> Registration {
        Registration::of(Some(stored), EXE, false)
    }

    #[test]
    fn no_entry_is_absent() {
        assert_eq!(Registration::of(None, EXE, false), Registration::Absent);
        assert_eq!(Registration::of(None, EXE, true), Registration::Absent);
    }

    #[test]
    fn the_command_written_for_an_exe_is_read_back_as_current() {
        let written = command(EXE);

        assert_eq!(gone(&written), Registration::Current);
        assert_eq!(
            Registration::of(Some(&written), EXE, true),
            Registration::Current
        );
    }

    #[test]
    fn quotes_are_optional_when_comparing() {
        assert_eq!(gone(EXE), Registration::Current);

        let padded = format!("  \"{EXE}\" ");

        assert_eq!(gone(&padded), Registration::Current);
    }

    #[test]
    fn case_differences_do_not_make_an_entry_another_file() {
        let shouted = r#""C:\PROGRAM FILES\POPLAR\POPLAR-WATCH.EXE""#;

        assert_eq!(gone(shouted), Registration::Current);
    }

    #[test]
    fn non_ascii_paths_compare_without_case() {
        let exe = r"D:\Übung\Widget\poplar-watch.exe";

        assert_eq!(
            Registration::of(Some(r#""d:\übung\widget\POPLAR-WATCH.exe""#), exe, false),
            Registration::Current
        );
    }

    #[test]
    fn an_entry_for_an_exe_that_is_gone_is_stale() {
        let old = r#""C:\Users\me\Downloads\poplar-watch.exe""#;

        assert_eq!(gone(old), Registration::Stale);
    }

    #[test]
    fn an_entry_for_another_copy_still_on_disk_is_left_to_it() {
        let installed = r#""C:\Users\me\Tools\poplar-watch.exe""#;
        let running = r"E:\poplar-watch.exe";

        assert_eq!(
            Registration::of(Some(installed), running, true),
            Registration::Elsewhere
        );
    }

    #[test]
    fn an_entry_with_arguments_is_not_this_exe() {
        let with_arguments = format!("\"{EXE}\" --snapshot out.png");

        assert_eq!(gone(&with_arguments), Registration::Stale);
        assert_eq!(
            Registration::of(Some(&with_arguments), EXE, true),
            Registration::Elsewhere
        );
    }

    #[test]
    fn unbalanced_quotes_are_not_stripped() {
        let opened = format!("\"{EXE}");
        let closed = format!("{EXE}\"");

        assert_eq!(gone(&opened), Registration::Stale);
        assert_eq!(gone(&closed), Registration::Stale);
    }

    #[test]
    fn only_one_pair_of_quotes_is_stripped() {
        let doubled = format!("\"\"{EXE}\"\"");

        assert_eq!(gone(&doubled), Registration::Stale);
    }

    #[test]
    fn an_empty_entry_is_not_this_exe() {
        assert_eq!(gone(""), Registration::Stale);
        assert_eq!(gone("\"\""), Registration::Stale);
    }

    #[test]
    fn a_path_that_only_shares_a_prefix_is_not_this_exe() {
        let longer = r#""C:\Program Files\Poplar\poplar-watch.exe.bak""#;

        assert_eq!(gone(longer), Registration::Stale);
    }

    #[test]
    fn the_target_is_the_quoted_path_or_the_whole_entry() {
        assert_eq!(target(&command(EXE)), EXE);
        assert_eq!(target(&format!("  \"{EXE}\" --snapshot out.png ")), EXE);
        assert_eq!(target(&format!(" {EXE} ")), EXE);
        assert_eq!(target(&format!("\"{EXE}")), EXE);
        assert_eq!(target(""), "");
    }
}
