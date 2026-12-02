//! Starting with Windows: what the per-user `Run` entry should hold for the running
//! executable, and whether the entry found there is that, something stale, or nothing.

/// How the stored `Run` entry relates to the executable that is running now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Registration {
    /// There is no entry.
    Absent,
    /// The entry starts this executable.
    Current,
    /// The entry exists but does not start this executable: the exe was moved or renamed
    /// since it was registered, or the entry holds something else. Sign-in start would
    /// fail or run the wrong file.
    Stale,
}

impl Registration {
    /// Compares the stored entry, if any, with the path of the running executable.
    ///
    /// Windows paths are case-insensitive, and the entry is a command line, so one pair of
    /// surrounding quotes and surrounding whitespace do not count. Anything else, such as
    /// arguments after the path, makes the entry stale.
    #[must_use]
    pub fn of(stored: Option<&str>, exe: &str) -> Self {
        let Some(stored) = stored else {
            return Self::Absent;
        };

        if same_path(unquote(stored), exe) {
            Self::Current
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

    #[test]
    fn no_entry_is_absent() {
        assert_eq!(Registration::of(None, EXE), Registration::Absent);
    }

    #[test]
    fn the_command_written_for_an_exe_is_read_back_as_current() {
        let written = command(EXE);

        assert_eq!(Registration::of(Some(&written), EXE), Registration::Current);
    }

    #[test]
    fn quotes_are_optional_when_comparing() {
        assert_eq!(Registration::of(Some(EXE), EXE), Registration::Current);

        let padded = format!("  \"{EXE}\" ");

        assert_eq!(Registration::of(Some(&padded), EXE), Registration::Current);
    }

    #[test]
    fn case_differences_do_not_make_an_entry_stale() {
        let shouted = r#""C:\PROGRAM FILES\POPLAR\POPLAR-WATCH.EXE""#;

        assert_eq!(Registration::of(Some(shouted), EXE), Registration::Current);
    }

    #[test]
    fn non_ascii_paths_compare_without_case() {
        let exe = r"D:\Übung\Widget\poplar-watch.exe";

        assert_eq!(
            Registration::of(Some(r#""d:\übung\widget\POPLAR-WATCH.exe""#), exe),
            Registration::Current
        );
    }

    #[test]
    fn an_entry_for_a_moved_exe_is_stale() {
        let old = r#""C:\Users\me\Downloads\poplar-watch.exe""#;

        assert_eq!(Registration::of(Some(old), EXE), Registration::Stale);
    }

    #[test]
    fn an_entry_with_arguments_is_stale() {
        let with_arguments = format!("\"{EXE}\" --snapshot out.png");

        assert_eq!(
            Registration::of(Some(&with_arguments), EXE),
            Registration::Stale
        );
    }

    #[test]
    fn unbalanced_quotes_are_not_stripped() {
        let opened = format!("\"{EXE}");
        let closed = format!("{EXE}\"");

        assert_eq!(Registration::of(Some(&opened), EXE), Registration::Stale);
        assert_eq!(Registration::of(Some(&closed), EXE), Registration::Stale);
    }

    #[test]
    fn only_one_pair_of_quotes_is_stripped() {
        let doubled = format!("\"\"{EXE}\"\"");

        assert_eq!(Registration::of(Some(&doubled), EXE), Registration::Stale);
    }

    #[test]
    fn an_empty_entry_is_stale() {
        assert_eq!(Registration::of(Some(""), EXE), Registration::Stale);
        assert_eq!(Registration::of(Some("\"\""), EXE), Registration::Stale);
    }

    #[test]
    fn a_path_that_only_shares_a_prefix_is_stale() {
        let longer = r#""C:\Program Files\Poplar\poplar-watch.exe.bak""#;

        assert_eq!(Registration::of(Some(longer), EXE), Registration::Stale);
    }
}
