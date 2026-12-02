//! The widget's settings and how they are parsed from the text of `config.toml`. Every key is
//! optional; keys left out keep their defaults. Finding and reading the file is the
//! executable's job.

use std::fmt;
use std::time::Duration;

use serde::Deserialize;

use crate::theme::{Rgb, Theme};

/// Name of the settings file, which sits next to the executable.
pub const FILE_NAME: &str = "config.toml";

/// Sampling period limits. Faster than 250 ms costs CPU for no readable gain; slower than a
/// minute makes the graph useless.
const MIN_INTERVAL_MS: u64 = 250;
const MAX_INTERVAL_MS: u64 = 60_000;

/// Default sampling period: once a second, the usual pace for a system monitor.
const DEFAULT_INTERVAL_MS: u64 = 1000;

/// Default distance from the anchor corner, in DIPs: clear of the screen edge without
/// drifting into the middle of the desktop.
const DEFAULT_MARGIN: f32 = 24.0;

/// Largest distance from the anchor corner, in DIPs: past any real desktop, yet small
/// enough that the margin in pixels at any scale stays far inside `i32`.
const MAX_MARGIN: f32 = 10_000.0;

/// Which corner of the primary monitor's work area the widget sits in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Anchor {
    /// The top-left corner.
    TopLeft,
    /// The top-right corner.
    TopRight,
    /// The bottom-left corner.
    BottomLeft,
    /// The bottom-right corner.
    BottomRight,
}

impl Anchor {
    /// The value as `config.toml` spells it.
    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Self::TopLeft => "top-left",
            Self::TopRight => "top-right",
            Self::BottomLeft => "bottom-left",
            Self::BottomRight => "bottom-right",
        }
    }
}

/// The settings in effect.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Config {
    /// The corner the widget sits in.
    pub anchor: Anchor,
    /// Horizontal distance from the anchor corner, in DIPs.
    pub margin_x: f32,
    /// Vertical distance from the anchor corner, in DIPs.
    pub margin_y: f32,
    /// Sampling period.
    pub interval: Duration,
    /// The ink and outline colours.
    pub theme: Theme,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            anchor: Anchor::TopRight,
            margin_x: DEFAULT_MARGIN,
            margin_y: DEFAULT_MARGIN,
            interval: Duration::from_millis(DEFAULT_INTERVAL_MS),
            theme: Theme::default(),
        }
    }
}

/// The file as written: everything optional, nothing unknown.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    anchor: Option<Anchor>,
    margin_x: Option<f32>,
    margin_y: Option<f32>,
    interval_ms: Option<u64>,
    color: Option<String>,
    outline_color: Option<String>,
}

/// Why the text of `config.toml` was not used.
#[derive(Debug)]
pub enum ConfigError {
    /// Not valid TOML, or a key or value the widget does not know.
    Syntax {
        /// 1-based line of the problem, when the parser knows it.
        line: Option<usize>,
        /// The parser's description, on one line.
        message: String,
    },
    /// A colour that is not `#RRGGBB`.
    Color {
        /// The key the colour was given for.
        key: &'static str,
        /// The value as written.
        value: String,
    },
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Syntax {
                line: Some(line),
                message,
            } => write!(f, "{FILE_NAME} line {line}: {message}"),
            Self::Syntax {
                line: None,
                message,
            } => write!(f, "{FILE_NAME}: {message}"),
            Self::Color { key, value } => {
                write!(
                    f,
                    "{FILE_NAME}: {key} = \"{value}\" is not a #RRGGBB colour"
                )
            }
        }
    }
}

impl std::error::Error for ConfigError {}

impl Config {
    /// Parses the file's contents. Keys left out keep their defaults.
    ///
    /// # Errors
    ///
    /// `ConfigError::Syntax` for text that is not valid TOML or names an unknown key or
    /// value, and `ConfigError::Color` for a colour that is not `#RRGGBB`.
    pub fn parse(text: &str) -> Result<Self, ConfigError> {
        let file: File = toml::from_str(text).map_err(|error| ConfigError::Syntax {
            line: error.span().map(|span| line_of(text, span.start)),
            // One line, since it is shown as a tooltip line and a menu item.
            message: error
                .message()
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" "),
        })?;

        let defaults = Self::default();

        let interval_ms = file
            .interval_ms
            .unwrap_or(DEFAULT_INTERVAL_MS)
            .clamp(MIN_INTERVAL_MS, MAX_INTERVAL_MS);

        Ok(Self {
            anchor: file.anchor.unwrap_or(defaults.anchor),
            margin_x: margin(file.margin_x, defaults.margin_x),
            margin_y: margin(file.margin_y, defaults.margin_y),
            interval: Duration::from_millis(interval_ms),
            theme: Theme {
                ink: color("color", file.color.as_deref(), defaults.theme.ink)?,
                outline: color(
                    "outline_color",
                    file.outline_color.as_deref(),
                    defaults.theme.outline,
                )?,
            },
        })
    }

    /// Every setting as `config.toml` text, which `parse` reads back to the same `Config`.
    #[must_use]
    pub fn to_toml(&self) -> String {
        Key::ALL
            .into_iter()
            .map(|key| key.line(self) + "\n")
            .collect()
    }

    /// `text` with `keys` set to their values in `self`. Each key's line is rewritten in
    /// place, so comments and every other key stay as written. Falls back to `to_toml` when
    /// the result would not read back as `self`, such as for a key written in an unusual form.
    #[must_use]
    pub fn update_toml(&self, text: &str, keys: &[Key]) -> String {
        let mut missing = keys.to_vec();
        let mut edited = String::with_capacity(text.len() + 64);

        for line in text.lines() {
            let found = missing.iter().position(|key| key.is_assigned_by(line));

            match found {
                Some(index) => {
                    edited.push_str(&missing.remove(index).line(self));
                    edited.push_str(after_value(line));
                }
                None => edited.push_str(line),
            }

            edited.push('\n');
        }

        for key in missing {
            edited.push_str(&key.line(self));
            edited.push('\n');
        }

        match Self::parse(&edited) {
            Ok(read_back) if read_back == *self => edited,
            Ok(_) | Err(_) => self.to_toml(),
        }
    }
}

/// A key of `config.toml`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Anchor,
    MarginX,
    MarginY,
    Interval,
    Color,
    OutlineColor,
}

impl Key {
    const ALL: [Self; 6] = [
        Self::Anchor,
        Self::MarginX,
        Self::MarginY,
        Self::Interval,
        Self::Color,
        Self::OutlineColor,
    ];

    fn name(self) -> &'static str {
        match self {
            Self::Anchor => "anchor",
            Self::MarginX => "margin_x",
            Self::MarginY => "margin_y",
            Self::Interval => "interval_ms",
            Self::Color => "color",
            Self::OutlineColor => "outline_color",
        }
    }

    /// `name = value` with the value this key has in `config`, without a line break.
    fn line(self, config: &Config) -> String {
        let name = self.name();

        match self {
            Self::Anchor => format!("{name} = \"{}\"", config.anchor.key()),
            // `Debug` prints the shortest text that reads back as the same `f32`, always with
            // a fraction or an exponent, so TOML reads it as a float.
            Self::MarginX => format!("{name} = {:?}", config.margin_x),
            Self::MarginY => format!("{name} = {:?}", config.margin_y),
            Self::Interval => format!("{name} = {}", config.interval.as_millis()),
            Self::Color => format!("{name} = \"{}\"", config.theme.ink),
            Self::OutlineColor => format!("{name} = \"{}\"", config.theme.outline),
        }
    }

    /// Whether `line` assigns this key, such as `key = 1` or `  key=1`.
    fn is_assigned_by(self, line: &str) -> bool {
        line.trim_start()
            .strip_prefix(self.name())
            .is_some_and(|rest| rest.trim_start().starts_with('='))
    }
}

/// What follows the value on an assignment line: the spacing and comment, if any.
fn after_value(line: &str) -> &str {
    let Some((_, value)) = line.split_once('=') else {
        return "";
    };

    let value = value.trim_start();
    let mut chars = value.char_indices();

    let end = match chars.next() {
        Some((_, quote @ ('"' | '\''))) => chars
            .find(|&(_, c)| c == quote)
            .map_or(value.len(), |(at, c)| at + c.len_utf8()),
        Some(_) => value
            .find(|c: char| c.is_whitespace() || c == '#')
            .unwrap_or(value.len()),
        None => value.len(),
    };

    value.get(end..).unwrap_or_default()
}

/// A margin as written, or `default`, limited to `0..=MAX_MARGIN`. NaN becomes 0.
fn margin(value: Option<f32>, default: f32) -> f32 {
    let value = value.unwrap_or(default);

    // `clamp` passes NaN through.
    if value.is_nan() {
        return 0.0;
    }

    value.clamp(0.0, MAX_MARGIN)
}

fn color(key: &'static str, value: Option<&str>, default: Rgb) -> Result<Rgb, ConfigError> {
    let Some(value) = value else {
        return Ok(default);
    };

    Rgb::parse(value).ok_or_else(|| ConfigError::Color {
        key,
        value: value.to_owned(),
    })
}

/// 1-based line number of a byte offset.
fn line_of(text: &str, offset: usize) -> usize {
    let before = text.get(..offset).unwrap_or(text);

    before.matches('\n').count() + 1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_file_is_all_defaults() -> Result<(), ConfigError> {
        assert_eq!(Config::parse("")?, Config::default());

        Ok(())
    }

    #[test]
    fn every_key_is_read() -> Result<(), ConfigError> {
        let config = Config::parse(
            "anchor = \"bottom-left\"\nmargin_x = 8.0\nmargin_y = 12.5\ninterval_ms = 2000\n\
             color = \"#FFCC00\"\noutline_color = \"000000\"\n",
        )?;

        assert_eq!(config.anchor, Anchor::BottomLeft);
        assert!((config.margin_x - 8.0).abs() < f32::EPSILON);
        assert!((config.margin_y - 12.5).abs() < f32::EPSILON);
        assert_eq!(config.interval, Duration::from_secs(2));
        assert_eq!(
            config.theme.ink,
            Rgb {
                red: 0xFF,
                green: 0xCC,
                blue: 0
            }
        );

        Ok(())
    }

    #[test]
    fn interval_is_clamped_to_its_limits() -> Result<(), ConfigError> {
        assert_eq!(
            Config::parse("interval_ms = 10")?.interval,
            Duration::from_millis(250)
        );

        assert_eq!(
            Config::parse("interval_ms = 999999")?.interval,
            Duration::from_secs(60)
        );

        Ok(())
    }

    #[test]
    fn margins_are_kept_between_zero_and_ten_thousand() -> Result<(), ConfigError> {
        let absurd = Config::parse(
            "margin_x = 1e30
margin_y = -5.0
",
        )?;

        assert!((absurd.margin_x - 10_000.0).abs() < f32::EPSILON);
        assert!(absurd.margin_y.abs() < f32::EPSILON);

        let infinite = Config::parse(
            "margin_x = inf
margin_y = nan
",
        )?;

        assert!((infinite.margin_x - 10_000.0).abs() < f32::EPSILON);
        assert!(infinite.margin_y.abs() < f32::EPSILON);

        Ok(())
    }

    #[test]
    fn syntax_errors_name_the_line() {
        let error = Config::parse("margin_x = 4\nanchor = top\n");

        assert!(
            matches!(error, Err(ConfigError::Syntax { line: Some(2), .. })),
            "{error:?}"
        );
    }

    #[test]
    fn unknown_keys_and_anchors_are_errors_not_silently_ignored() {
        assert!(matches!(
            Config::parse("colour = \"#fff\""),
            Err(ConfigError::Syntax { .. })
        ));
        assert!(matches!(
            Config::parse("anchor = \"middle\""),
            Err(ConfigError::Syntax { .. })
        ));
    }

    #[test]
    fn syntax_messages_fit_on_one_line() {
        let message = match Config::parse("color = \"#fff\nanchor = [") {
            Ok(_) => String::new(),
            Err(error) => error.to_string(),
        };

        assert!(
            !message.is_empty() && !message.contains('\n'),
            "{message:?}"
        );
    }

    #[test]
    fn written_text_reads_back_as_the_same_config() -> Result<(), ConfigError> {
        let config = Config::parse(
            "anchor = \"bottom-left\"\nmargin_x = 7.3\nmargin_y = 0.0\ninterval_ms = 3000\n\
             color = \"#12ab34\"\noutline_color = \"#FEDCBA\"\n",
        )?;

        assert_eq!(Config::parse(&config.to_toml())?, config);
        assert_eq!(
            Config::parse(&Config::default().to_toml())?,
            Config::default()
        );

        Ok(())
    }

    #[test]
    fn updating_rewrites_only_the_given_keys_and_keeps_the_rest_as_written(
    ) -> Result<(), ConfigError> {
        let text = "# my widget\nanchor = \"top-left\"   # corner\nmargin_x = 8\n\n\
                    color = '#FF0000' # red\n";

        let mut config = Config::parse(text)?;
        config.anchor = Anchor::BottomRight;
        config.theme.ink = Rgb::from_hex(0x00_FF_00);

        let updated = config.update_toml(text, &[Key::Anchor, Key::Color]);

        assert_eq!(
            updated,
            "# my widget\nanchor = \"bottom-right\"   # corner\nmargin_x = 8\n\n\
             color = \"#00FF00\" # red\n"
        );

        Ok(())
    }

    #[test]
    fn updating_appends_keys_the_text_does_not_have() -> Result<(), ConfigError> {
        let text = "margin_y = 40.0";

        let mut config = Config::parse(text)?;
        config.interval = Duration::from_secs(5);

        let updated = config.update_toml(text, &[Key::Interval]);

        assert_eq!(updated, "margin_y = 40.0\ninterval_ms = 5000\n");

        Ok(())
    }

    #[test]
    fn updating_a_key_in_an_unusual_form_falls_back_to_writing_every_key() -> Result<(), ConfigError>
    {
        let text = "\"anchor\" = \"top-left\"\nmargin_x = 3.5\n";

        let mut config = Config::parse(text)?;
        config.anchor = Anchor::BottomLeft;

        let updated = config.update_toml(text, &[Key::Anchor]);
        let read_back = Config::parse(&updated)?;

        assert_eq!(read_back, config);
        assert!((read_back.margin_x - 3.5).abs() < f32::EPSILON);

        Ok(())
    }

    #[test]
    fn a_bad_colour_names_its_key() {
        let error = Config::parse("outline_color = \"black\"");

        assert!(
            matches!(
                error,
                Err(ConfigError::Color {
                    key: "outline_color",
                    ..
                })
            ),
            "{error:?}"
        );
    }
}
