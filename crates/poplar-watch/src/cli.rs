//! Command-line arguments. None runs the widget; `--snapshot <out.png>` renders one frame of
//! it to a file instead, with options for the mascot's state and the background.

use std::ffi::OsString;
use std::fmt;
use std::path::PathBuf;
use std::time::Duration;

use poplar_core::mascot::state::{Mouth, Phase, Stage};
use poplar_core::metrics::Percent;
use poplar_core::theme::Rgb;

/// Largest `--scale`: past 4x the baked sprites would be enlarged more than they hold up to.
const MAX_SCALE: f32 = 4.0;

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Mode {
    Widget,
    Snapshot(Snapshot),
}

/// What to render for `--snapshot`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Snapshot {
    pub(crate) output: PathBuf,
    pub(crate) cpu: Percent,
    pub(crate) phase: Phase,
    /// The animation clock.
    pub(crate) time: Duration,
    /// How far the held branch is eaten, while eating.
    pub(crate) stage: Stage,
    pub(crate) mouth: Mouth,
    pub(crate) background: Rgb,
    /// Pixels per DIP.
    pub(crate) scale: f32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ArgsError {
    MissingValue(&'static str),
    InvalidValue {
        flag: &'static str,
        value: String,
    },
    Unknown(String),
    /// Snapshot options given without `--snapshot`.
    NoSnapshot,
}

impl fmt::Display for ArgsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingValue(flag) => write!(f, "{flag} needs a value"),
            Self::InvalidValue { flag, value } => write!(f, "invalid value for {flag}: {value}"),
            Self::Unknown(argument) => write!(f, "unknown argument: {argument}"),
            Self::NoSnapshot => f.write_str(
                "usage: poplar-watch [--snapshot <out.png> [--cpu <0-100>] \
                 [--state eating|gulp|reach|lift|drowsy|settling|sleeping|waking] \
                 [--time <seconds>] [--stage <1-5>] [--mouth closed|open] \
                 [--background <hex>] [--scale <factor>]]",
            ),
        }
    }
}

impl std::error::Error for ArgsError {}

/// CPU load shown when `--cpu` is not given: busy enough that the beaver chews visibly.
const DEFAULT_CPU: f32 = 35.0;

/// Background when `--background` is not given: a mid blue, like a typical wallpaper.
const DEFAULT_BACKGROUND: Rgb = Rgb {
    red: 0x1B,
    green: 0x3A,
    blue: 0x6B,
};

/// Longest `--time`, in seconds; the animation repeats long before a day is up.
const MAX_TIME: f32 = 86_400.0;

/// The options `--snapshot` accepts. Every one takes a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Flag {
    Snapshot,
    Cpu,
    State,
    Time,
    Stage,
    Mouth,
    Background,
    Scale,
}

impl Flag {
    const ALL: [Self; 8] = [
        Self::Snapshot,
        Self::Cpu,
        Self::State,
        Self::Time,
        Self::Stage,
        Self::Mouth,
        Self::Background,
        Self::Scale,
    ];

    fn name(self) -> &'static str {
        match self {
            Self::Snapshot => "--snapshot",
            Self::Cpu => "--cpu",
            Self::State => "--state",
            Self::Time => "--time",
            Self::Stage => "--stage",
            Self::Mouth => "--mouth",
            Self::Background => "--background",
            Self::Scale => "--scale",
        }
    }

    fn parse(arg: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|flag| flag.name() == arg)
    }
}

/// Parses the arguments after the program name.
pub(crate) fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Mode, ArgsError> {
    let mut args = args
        .into_iter()
        .map(|arg| arg.to_string_lossy().into_owned());

    let mut output = None;

    let mut snapshot = Snapshot {
        output: PathBuf::new(),
        cpu: Percent::new(DEFAULT_CPU),
        phase: Phase::Eating,
        time: Duration::ZERO,
        stage: Stage::FIRST,
        mouth: Mouth::Closed,
        background: DEFAULT_BACKGROUND,
        scale: 1.0,
    };

    let mut any = false;

    while let Some(arg) = args.next() {
        any = true;

        let Some(flag) = Flag::parse(&arg) else {
            return Err(ArgsError::Unknown(arg));
        };

        let value = args.next().ok_or(ArgsError::MissingValue(flag.name()))?;

        let invalid = || ArgsError::InvalidValue {
            flag: flag.name(),
            value: value.clone(),
        };

        match flag {
            Flag::Snapshot => output = Some(PathBuf::from(&value)),
            Flag::Cpu => {
                snapshot.cpu = Percent::new(number(&value, 0.0..=100.0).ok_or_else(invalid)?);
            }
            Flag::State => snapshot.phase = phase(&value).ok_or_else(invalid)?,
            Flag::Time => {
                let seconds = number(&value, 0.0..=MAX_TIME).ok_or_else(invalid)?;
                snapshot.time = Duration::from_secs_f32(seconds);
            }
            Flag::Stage => {
                let number = value.parse().ok().and_then(Stage::new);
                snapshot.stage = number.ok_or_else(invalid)?;
            }
            Flag::Mouth => snapshot.mouth = mouth(&value).ok_or_else(invalid)?,
            Flag::Background => snapshot.background = Rgb::parse(&value).ok_or_else(invalid)?,
            Flag::Scale => snapshot.scale = number(&value, 0.5..=MAX_SCALE).ok_or_else(invalid)?,
        }
    }

    match output {
        Some(output) => Ok(Mode::Snapshot(Snapshot { output, ..snapshot })),
        None if any => Err(ArgsError::NoSnapshot),
        None => Ok(Mode::Widget),
    }
}

fn number(text: &str, range: std::ops::RangeInclusive<f32>) -> Option<f32> {
    text.parse().ok().filter(|value| range.contains(value))
}

fn mouth(text: &str) -> Option<Mouth> {
    match text {
        "closed" => Some(Mouth::Closed),
        "open" => Some(Mouth::Open),
        _ => None,
    }
}

fn phase(text: &str) -> Option<Phase> {
    match text {
        "eating" => Some(Phase::Eating),
        "gulp" => Some(Phase::Gulp),
        "reach" => Some(Phase::Reach),
        "lift" => Some(Phase::Lift),
        "drowsy" => Some(Phase::Drowsy),
        "settling" => Some(Phase::Settling),
        "sleeping" => Some(Phase::Sleeping),
        "waking" => Some(Phase::Waking),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(args: &[&str]) -> Result<Mode, ArgsError> {
        parse(args.iter().map(OsString::from))
    }

    #[test]
    fn no_arguments_runs_the_widget() {
        assert_eq!(run(&[]), Ok(Mode::Widget));
    }

    #[test]
    fn snapshot_options_are_read() -> Result<(), ArgsError> {
        let mode = run(&[
            "--snapshot",
            "b.png",
            "--cpu",
            "90",
            "--state",
            "sleeping",
            "--time",
            "0.3",
            "--stage",
            "4",
            "--mouth",
            "open",
            "--background",
            "#F3EAD8",
            "--scale",
            "2",
        ])?;

        let Mode::Snapshot(snapshot) = mode else {
            return Err(ArgsError::NoSnapshot);
        };

        assert_eq!(snapshot.output, PathBuf::from("b.png"));
        assert!((snapshot.cpu.value() - 90.0).abs() < f32::EPSILON);
        assert_eq!(snapshot.phase, Phase::Sleeping);
        assert!(snapshot.time.abs_diff(Duration::from_millis(300)) < Duration::from_micros(1));
        assert_eq!(Some(snapshot.stage), Stage::new(4));
        assert_eq!(snapshot.mouth, Mouth::Open);
        assert!((snapshot.scale - 2.0).abs() < f32::EPSILON);
        assert_eq!(snapshot.background.red, 0xF3);

        Ok(())
    }

    #[test]
    fn out_of_range_and_unknown_values_are_rejected() {
        assert!(matches!(
            run(&["--snapshot", "a.png", "--cpu", "140"]),
            Err(ArgsError::InvalidValue { .. })
        ));
        assert!(matches!(
            run(&["--snapshot", "a.png", "--state", "dancing"]),
            Err(ArgsError::InvalidValue { .. })
        ));
        assert!(matches!(
            run(&["--snapshot", "a.png", "--stage", "6"]),
            Err(ArgsError::InvalidValue { .. })
        ));
        assert!(matches!(
            run(&["--snapshot", "a.png", "--mouth", "ajar"]),
            Err(ArgsError::InvalidValue { .. })
        ));
        assert_eq!(
            run(&["--frobnicate"]),
            Err(ArgsError::Unknown("--frobnicate".to_owned()))
        );
    }

    #[test]
    fn a_flag_without_its_value_is_an_error() {
        assert_eq!(
            run(&["--snapshot"]),
            Err(ArgsError::MissingValue("--snapshot"))
        );
    }

    #[test]
    fn options_without_snapshot_are_an_error() {
        assert_eq!(run(&["--cpu", "20"]), Err(ArgsError::NoSnapshot));
    }
}
