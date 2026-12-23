use std::fmt;
use std::time::Duration;

use serde::Deserialize;

use crate::theme::{Rgb, Theme};

pub const FILE_NAME: &str = "config.toml";

const MIN_INTERVAL_MS: u64 = 250;
const MAX_INTERVAL_MS: u64 = 60_000;

const DEFAULT_INTERVAL_MS: u64 = 1000;

const DEFAULT_MARGIN: f32 = 24.0;

const MAX_MARGIN: f32 = 10_000.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Anchor {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl Anchor {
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

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Config {
    pub anchor: Anchor,
    pub margin_x: f32,
    pub margin_y: f32,
    pub interval: Duration,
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

#[derive(Debug)]
pub enum ConfigError {
    Syntax {
        line: Option<usize>,
        message: String,
    },
    Color {
        key: &'static str,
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
    pub fn parse(text: &str) -> Result<Self, ConfigError> {
        let file: File = toml::from_str(text).map_err(|error| ConfigError::Syntax {
            line: error.span().map(|span| line_of(text, span.start)),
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

    #[must_use]
    pub fn to_toml(&self) -> String {
        Key::ALL
            .into_iter()
            .map(|key| key.line(self) + "\n")
            .collect()
    }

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

    fn line(self, config: &Config) -> String {
        let name = self.name();

        match self {
            Self::Anchor => format!("{name} = \"{}\"", config.anchor.key()),
            Self::MarginX => format!("{name} = {:?}", config.margin_x),
            Self::MarginY => format!("{name} = {:?}", config.margin_y),
            Self::Interval => format!("{name} = {}", config.interval.as_millis()),
            Self::Color => format!("{name} = \"{}\"", config.theme.ink),
            Self::OutlineColor => format!("{name} = \"{}\"", config.theme.outline),
        }
    }

    fn is_assigned_by(self, line: &str) -> bool {
        line.trim_start()
            .strip_prefix(self.name())
            .is_some_and(|rest| rest.trim_start().starts_with('='))
    }
}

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

fn margin(value: Option<f32>, default: f32) -> f32 {
    let value = value.unwrap_or(default);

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
