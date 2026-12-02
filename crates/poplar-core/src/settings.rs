//! The settings the tray menu offers: its submenus, their items and labels, which item
//! matches the settings in effect, and what choosing one changes.

use std::time::Duration;

use crate::config::{Anchor, Config, ConfigError, Key};
use crate::theme::{Rgb, Theme};

/// A submenu of the tray menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    Position,
    Interval,
    Color,
}

impl Group {
    /// The submenus in menu order.
    pub const ALL: [Self; 3] = [Self::Position, Self::Interval, Self::Color];

    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Position => "Position",
            Self::Interval => "Update every",
            Self::Color => "Color",
        }
    }

    /// The submenu's items in menu order. Items are only ever added at the end, so an
    /// item's place in its group stays the same across versions.
    #[must_use]
    pub fn choices(self) -> &'static [Choice] {
        match self {
            Self::Position => &POSITIONS,
            Self::Interval => &INTERVALS,
            Self::Color => &COLORS,
        }
    }
}

const POSITIONS: [Choice; 4] = [
    Choice::Position(Anchor::TopLeft),
    Choice::Position(Anchor::TopRight),
    Choice::Position(Anchor::BottomLeft),
    Choice::Position(Anchor::BottomRight),
];

const INTERVALS: [Choice; 3] = [
    Choice::Interval(Pace::OneSecond),
    Choice::Interval(Pace::TwoSeconds),
    Choice::Interval(Pace::FiveSeconds),
];

const COLORS: [Choice; 7] = [
    Choice::Color(Palette::White),
    Choice::Color(Palette::Black),
    Choice::Color(Palette::Brown),
    Choice::Color(Palette::Yellow),
    Choice::Color(Palette::Beige),
    Choice::Color(Palette::Cream),
    Choice::Color(Palette::DarkBrown),
];

/// A sampling period the menu offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pace {
    OneSecond,
    TwoSeconds,
    FiveSeconds,
}

impl Pace {
    #[must_use]
    pub fn period(self) -> Duration {
        match self {
            Self::OneSecond => Duration::from_secs(1),
            Self::TwoSeconds => Duration::from_secs(2),
            Self::FiveSeconds => Duration::from_secs(5),
        }
    }
}

/// A colour pair the menu offers. All but `DarkBrown` pair an ink with an outline of opposite
/// lightness, so one of the two always stands out from the wallpaper behind it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Palette {
    /// Near-white ink with a near-black outline: the default.
    White,
    /// Near-black ink with a near-white outline.
    Black,
    /// Beaver brown ink with a dark brown outline.
    Brown,
    /// Pale yellow ink with a dark brown outline.
    Yellow,
    /// Beige ink with a dark brown outline.
    Beige,
    /// Warm off-white ink with a dark brown outline.
    Cream,
    /// Dark brown ink with a near-black outline, so the beaver's eyes are dark. The one pair
    /// meant for light wallpaper only: on a dark one neither colour stands out.
    DarkBrown,
}

impl Palette {
    #[must_use]
    pub fn theme(self) -> Theme {
        let pair = |ink, outline| Theme {
            ink: Rgb::from_hex(ink),
            outline: Rgb::from_hex(outline),
        };

        match self {
            Self::White => Theme::default(),
            Self::Black => pair(0x15_18_1D, 0xF2_F2_F0),
            Self::Brown => pair(0xB9_89_5B, 0x1E_13_0A),
            Self::Yellow => pair(0xFF_E4_9A, 0x2A_1F_08),
            Self::Beige => pair(0xEB_D8_BE, 0x23_1A_10),
            Self::Cream => pair(0xFF_F3_CF, 0x2A_21_10),
            Self::DarkBrown => pair(0x85_5B_39, 0x14_0C_06),
        }
    }
}

/// An item of one of the settings submenus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    Position(Anchor),
    Interval(Pace),
    Color(Palette),
}

impl Choice {
    #[must_use]
    pub fn group(self) -> Group {
        match self {
            Self::Position(_) => Group::Position,
            Self::Interval(_) => Group::Interval,
            Self::Color(_) => Group::Color,
        }
    }

    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Position(Anchor::TopLeft) => "Top left",
            Self::Position(Anchor::TopRight) => "Top right",
            Self::Position(Anchor::BottomLeft) => "Bottom left",
            Self::Position(Anchor::BottomRight) => "Bottom right",
            Self::Interval(Pace::OneSecond) => "1 s",
            Self::Interval(Pace::TwoSeconds) => "2 s",
            Self::Interval(Pace::FiveSeconds) => "5 s",
            Self::Color(Palette::White) => "White",
            Self::Color(Palette::Black) => "Black",
            Self::Color(Palette::Brown) => "Brown",
            Self::Color(Palette::Yellow) => "Yellow",
            Self::Color(Palette::Beige) => "Beige",
            Self::Color(Palette::Cream) => "Cream",
            Self::Color(Palette::DarkBrown) => "Dark brown",
        }
    }

    /// Whether `config` already has this item's setting. A value written by hand that no
    /// item offers, such as a 3 s interval, matches no item of its group.
    #[must_use]
    pub fn is_current(self, config: &Config) -> bool {
        match self {
            Self::Position(anchor) => config.anchor == anchor,
            Self::Interval(pace) => config.interval == pace.period(),
            Self::Color(palette) => config.theme == palette.theme(),
        }
    }

    /// Changes `config` to this item's setting, leaving everything else as it was.
    pub fn apply(self, config: &mut Config) {
        match self {
            Self::Position(anchor) => config.anchor = anchor,
            Self::Interval(pace) => config.interval = pace.period(),
            Self::Color(palette) => config.theme = palette.theme(),
        }
    }

    /// The text of `config.toml` with this item chosen, from its current text (empty when
    /// there is no file yet). Only this item's keys change; the rest stays as written.
    ///
    /// # Errors
    ///
    /// The current text's `ConfigError`: a file that does not parse is left for the user to
    /// fix rather than overwritten.
    pub fn saved_text(self, current: &str) -> Result<String, ConfigError> {
        let mut config = Config::parse(current)?;
        self.apply(&mut config);

        Ok(config.update_toml(current, self.keys()))
    }

    /// The keys of `config.toml` this item sets.
    fn keys(self) -> &'static [Key] {
        match self {
            Self::Position(_) => &[Key::Anchor],
            Self::Interval(_) => &[Key::Interval],
            Self::Color(_) => &[Key::Color, Key::OutlineColor],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all_choices() -> impl Iterator<Item = Choice> {
        Group::ALL
            .into_iter()
            .flat_map(|group| group.choices().iter().copied())
    }

    #[test]
    fn every_choice_sits_in_its_own_group() {
        for group in Group::ALL {
            assert!(group.choices().iter().all(|choice| choice.group() == group));
        }
    }

    #[test]
    fn white_is_the_default_theme() {
        assert_eq!(Palette::White.theme(), Theme::default());
    }

    #[test]
    fn labels_and_palettes_are_all_different() {
        let mut labels: Vec<&str> = all_choices().map(Choice::label).collect();
        let count = labels.len();
        labels.sort_unstable();
        labels.dedup();

        assert_eq!(labels.len(), count);

        let mut themes: Vec<String> = COLORS
            .iter()
            .filter_map(|choice| match choice {
                Choice::Color(palette) => Some(format!("{:?}", palette.theme())),
                Choice::Position(_) | Choice::Interval(_) => None,
            })
            .collect();
        themes.sort_unstable();
        themes.dedup();

        assert_eq!(themes.len(), COLORS.len());
    }

    #[test]
    fn defaults_match_exactly_one_item_per_group() {
        let config = Config::default();

        for group in Group::ALL {
            let current = group
                .choices()
                .iter()
                .filter(|choice| choice.is_current(&config))
                .count();

            assert_eq!(current, 1, "{group:?}");
        }
    }

    #[test]
    fn applying_a_choice_makes_it_current_and_leaves_other_groups_alone() -> Result<(), ConfigError>
    {
        let original = Config::parse("anchor = \"bottom-left\"\ninterval_ms = 3000\n")?;

        for choice in all_choices() {
            let mut config = original;
            choice.apply(&mut config);

            assert!(choice.is_current(&config), "{choice:?}");
            assert_eq!(config.margin_x.to_bits(), original.margin_x.to_bits());
            assert_eq!(config.margin_y.to_bits(), original.margin_y.to_bits());

            match choice.group() {
                Group::Position => assert_eq!(config.theme, original.theme),
                Group::Interval => assert_eq!(config.anchor, original.anchor),
                Group::Color => assert_eq!(config.interval, original.interval),
            }
        }

        Ok(())
    }

    #[test]
    fn a_hand_written_value_no_item_offers_matches_no_item() -> Result<(), ConfigError> {
        let config = Config::parse("interval_ms = 3000\ncolor = \"#FF0000\"\n")?;

        assert!(!INTERVALS.iter().any(|choice| choice.is_current(&config)));
        assert!(!COLORS.iter().any(|choice| choice.is_current(&config)));

        Ok(())
    }

    #[test]
    fn every_choice_saved_to_a_new_file_reads_back() -> Result<(), ConfigError> {
        for choice in all_choices() {
            let text = choice.saved_text("")?;

            assert!(
                choice.is_current(&Config::parse(&text)?),
                "{choice:?}: {text}"
            );
        }

        Ok(())
    }

    #[test]
    fn saving_keeps_margins_and_values_of_other_groups() -> Result<(), ConfigError> {
        let text = "margin_x = 5.5\nmargin_y = 60.0\ninterval_ms = 3000\ncolor = \"#FF0000\"\n";

        let saved = Choice::Position(Anchor::BottomLeft).saved_text(text)?;

        assert_eq!(saved, format!("{text}anchor = \"bottom-left\"\n"));

        Ok(())
    }

    #[test]
    fn a_colour_sets_both_ink_and_outline() -> Result<(), ConfigError> {
        let saved = Choice::Color(Palette::Black).saved_text("color = \"#FF0000\"\n")?;

        assert_eq!(Config::parse(&saved)?.theme, Palette::Black.theme());
        assert_eq!(saved, "color = \"#15181D\"\noutline_color = \"#F2F2F0\"\n");

        Ok(())
    }

    #[test]
    fn a_file_that_does_not_parse_is_not_saved_over() {
        let saved = Choice::Interval(Pace::OneSecond).saved_text("anchor = middle");

        assert!(
            matches!(saved, Err(ConfigError::Syntax { .. })),
            "{saved:?}"
        );
    }
}
