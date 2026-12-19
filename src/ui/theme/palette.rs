//! The editable theme colors and the interface tokens derived from them.
//!
//! A [`Palette`] holds the eleven colors the Appearance page edits. Every other
//! interface color (hover states, borders, secondary text, grid subdivisions…) is
//! derived from those so a theme stays coherent with only a handful of choices.

use eframe::egui::Color32;
use serde::{Deserialize, Serialize};
use std::sync::RwLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Palette {
    #[serde(with = "hex")]
    pub panels: [u8; 3],
    #[serde(with = "hex")]
    pub controls: [u8; 3],
    #[serde(with = "hex")]
    pub voice_accent: [u8; 3],
    #[serde(with = "hex")]
    pub instrument_accent: [u8; 3],
    #[serde(with = "hex")]
    pub grid_light: [u8; 3],
    #[serde(with = "hex")]
    pub grid_dark: [u8; 3],
    #[serde(with = "hex")]
    pub piano_light: [u8; 3],
    #[serde(with = "hex")]
    pub piano_dark: [u8; 3],
    #[serde(with = "hex")]
    pub text: [u8; 3],
    #[serde(with = "hex")]
    pub grid_lines: [u8; 3],
    #[serde(with = "hex")]
    pub chrome: [u8; 3],
}

impl Default for Palette {
    fn default() -> Self {
        Self::DEFAULT
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Slot {
    Panels,
    Controls,
    VoiceAccent,
    InstrumentAccent,
    GridLight,
    GridDark,
    PianoLight,
    PianoDark,
    Text,
    GridLines,
    Chrome,
}

impl Slot {
    pub const ALL: [Self; 11] = [
        Self::Panels,
        Self::Controls,
        Self::VoiceAccent,
        Self::InstrumentAccent,
        Self::GridLight,
        Self::GridDark,
        Self::PianoLight,
        Self::PianoDark,
        Self::Text,
        Self::GridLines,
        Self::Chrome,
    ];

    pub fn label(self) -> &'static str {
        crate::i18n::t(match self {
            Self::Panels => "Main Panels",
            Self::Controls => "Buttons / Controls",
            Self::VoiceAccent => "Voice Accent",
            Self::InstrumentAccent => "Instrument Accent",
            Self::GridLight => "Grid (Light Rows)",
            Self::GridDark => "Grid (Dark Rows)",
            Self::PianoLight => "Piano (Light Keys)",
            Self::PianoDark => "Piano (Dark Keys)",
            Self::Text => "Text",
            Self::GridLines => "Grid Lines",
            Self::Chrome => "Tabs / Menu Bar",
        })
    }
}

impl Palette {
    pub const DEFAULT: Self = Self {
        panels: [45, 43, 46],
        controls: [68, 66, 71],
        voice_accent: [125, 178, 53],
        instrument_accent: [72, 156, 229],
        grid_light: [39, 39, 41],
        grid_dark: [31, 31, 33],
        piano_light: [147, 145, 155],
        piano_dark: [31, 31, 33],
        text: [201, 199, 204],
        grid_lines: [105, 102, 108],
        chrome: [27, 27, 29],
    };

    pub fn get(&self, slot: Slot) -> [u8; 3] {
        *self.slot(slot)
    }

    pub fn slot_mut(&mut self, slot: Slot) -> &mut [u8; 3] {
        match slot {
            Slot::Panels => &mut self.panels,
            Slot::Controls => &mut self.controls,
            Slot::VoiceAccent => &mut self.voice_accent,
            Slot::InstrumentAccent => &mut self.instrument_accent,
            Slot::GridLight => &mut self.grid_light,
            Slot::GridDark => &mut self.grid_dark,
            Slot::PianoLight => &mut self.piano_light,
            Slot::PianoDark => &mut self.piano_dark,
            Slot::Text => &mut self.text,
            Slot::GridLines => &mut self.grid_lines,
            Slot::Chrome => &mut self.chrome,
        }
    }

    fn slot(&self, slot: Slot) -> &[u8; 3] {
        match slot {
            Slot::Panels => &self.panels,
            Slot::Controls => &self.controls,
            Slot::VoiceAccent => &self.voice_accent,
            Slot::InstrumentAccent => &self.instrument_accent,
            Slot::GridLight => &self.grid_light,
            Slot::GridDark => &self.grid_dark,
            Slot::PianoLight => &self.piano_light,
            Slot::PianoDark => &self.piano_dark,
            Slot::Text => &self.text,
            Slot::GridLines => &self.grid_lines,
            Slot::Chrome => &self.chrome,
        }
    }

    pub fn color(&self, slot: Slot) -> Color32 {
        rgb(self.get(slot))
    }
}

pub fn rgb([r, g, b]: [u8; 3]) -> Color32 {
    Color32::from_rgb(r, g, b)
}

/// Every color the interface paints with, resolved once whenever the palette changes.
#[derive(Clone, Copy)]
pub struct Tokens {
    pub palette: Palette,
    pub background: Color32,
    pub panel: Color32,
    pub canvas: Color32,
    pub row: Color32,
    pub black_row: Color32,
    pub grid: Color32,
    pub row_line: Color32,
    pub bar_line: Color32,
    pub beat_line: Color32,
    pub subdivision_line: Color32,
    pub white_key: Color32,
    pub white_key_edge: Color32,
    pub white_key_label: Color32,
    pub black_key: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub icon_tool: Color32,
    pub edge: Color32,
    pub border: Color32,
    pub button: Color32,
    pub button_hover: Color32,
    pub button_active: Color32,
    pub dialog: Color32,
    pub dialog_border: Color32,
    pub surface: Color32,
    pub divider: Color32,
}

impl Tokens {
    pub fn resolve(palette: Palette) -> Self {
        let p = |slot| palette.color(slot);
        let (panel, controls, text, chrome) =
            (p(Slot::Panels), p(Slot::Controls), p(Slot::Text), p(Slot::Chrome));
        let (grid_dark, lines, white_key, black_key) =
            (p(Slot::GridDark), p(Slot::GridLines), p(Slot::PianoLight), p(Slot::PianoDark));
        Self {
            palette,
            background: chrome,
            panel,
            canvas: chrome.lerp_to_gamma(panel, 0.45),
            row: p(Slot::GridLight),
            black_row: grid_dark,
            grid: lines.lerp_to_gamma(grid_dark, 0.64),
            // FL's note separators sit just below the dark-row color, making
            // adjacent natural-note rows distinct without bright grid stripes.
            row_line: Color32::from_rgb(
                grid_dark.r().saturating_sub(3),
                grid_dark.g().saturating_sub(3),
                grid_dark.b().saturating_sub(3),
            ),
            bar_line: lines,
            beat_line: lines.lerp_to_gamma(grid_dark, 0.47),
            subdivision_line: lines.lerp_to_gamma(grid_dark, 0.70),
            white_key,
            white_key_edge: white_key.lerp_to_gamma(black_key, 0.58),
            white_key_label: white_key.lerp_to_gamma(black_key, 0.68),
            black_key,
            text,
            muted: text.lerp_to_gamma(panel, 0.42),
            icon_tool: text.lerp_to_gamma(panel, 0.13),
            edge: chrome.lerp_to_gamma(Color32::BLACK, 0.22),
            border: panel.lerp_to_gamma(text, 0.077),
            button: controls,
            button_hover: controls.lerp_to_gamma(text, 0.075),
            button_active: controls.lerp_to_gamma(text, 0.113),
            // Window surfaces follow Main Panels only; Buttons / Controls never tints them.
            dialog: panel.lerp_to_gamma(text, 0.065),
            dialog_border: panel.lerp_to_gamma(text, 0.18),
            surface: panel.lerp_to_gamma(text, 0.10),
            divider: panel.lerp_to_gamma(text, 0.20),
        }
    }
}

static CURRENT: RwLock<Option<Tokens>> = RwLock::new(None);

pub fn tokens() -> Tokens {
    let current = *CURRENT.read().unwrap_or_else(|e| e.into_inner());
    current.unwrap_or_else(|| Tokens::resolve(Palette::DEFAULT))
}

/// Replaces the live palette; returns false when it was already current.
pub fn set(palette: Palette) -> bool {
    let mut current = CURRENT.write().unwrap_or_else(|e| e.into_inner());
    if current.is_some_and(|tokens| tokens.palette == palette) {
        return false;
    }
    *current = Some(Tokens::resolve(palette));
    true
}

mod hex {
    use serde::{Deserialize, Deserializer, Serializer, de::Error};

    pub fn serialize<S: Serializer>(value: &[u8; 3], serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&format!("#{:02X}{:02X}{:02X}", value[0], value[1], value[2]))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<[u8; 3], D::Error> {
        let text = String::deserialize(deserializer)?;
        let digits = text
            .strip_prefix('#')
            .filter(|digits| digits.len() == 6 && digits.is_ascii())
            .ok_or_else(|| D::Error::custom(format!("invalid color {text:?}, expected #RRGGBB")))?;
        let channel = |index: usize| {
            u8::from_str_radix(&digits[index..index + 2], 16)
                .map_err(|_| D::Error::custom(format!("invalid color {text:?}")))
        };
        Ok([channel(0)?, channel(2)?, channel(4)?])
    }
}
