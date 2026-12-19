//! Vietnamese singing data. No voice ships Vietnamese phones, so RynthVX
//! spells Vietnamese with its own phoneme set and sings each phone with the
//! nearest phone of a language the voice already knows.
mod phonemes;

pub use phonemes::{PhoneSource, VIETNAMESE_PHONEMES, VietnamesePhoneme, vietnamese_phoneme};

use super::Extra;
use serde::{Deserialize, Serialize};

/// Note attribute that selects the pronunciation of a Vietnamese note.
pub const VIETNAMESE_DIALECT_ATTRIBUTE: &str = "vietnameseDialect";

/// Voice property that turns the sung tone inflections of Vietnamese notes
/// on or off. They are on unless the property is "false".
pub const VIETNAMESE_TONE_INFLECTION_PROPERTY: &str = "vietnameseToneInflection";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VietnameseDialect {
    #[default]
    Northern,
    Southern,
}

impl VietnameseDialect {
    pub const ALL: [Self; 2] = [Self::Northern, Self::Southern];

    pub fn id(self) -> &'static str {
        match self {
            Self::Northern => "northern",
            Self::Southern => "southern",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Northern => "Northern (Hà Nội)",
            Self::Southern => "Southern (Sài Gòn)",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|dialect| dialect.id() == value)
    }

    /// The dialect a note's attributes select; notes without one sing Northern.
    pub fn of(attributes: &Extra) -> Self {
        attributes
            .get(VIETNAMESE_DIALECT_ATTRIBUTE)
            .and_then(serde_json::Value::as_str)
            .and_then(Self::parse)
            .unwrap_or_default()
    }
}

/// The tone a Vietnamese syllable is sung with, in its note's dialect.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SungTone {
    pub tone: VietnameseTone,
    pub dialect: VietnameseDialect,
}

/// The six tones of standard Vietnamese, named after their diacritics.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VietnameseTone {
    /// Level, unmarked.
    Ngang,
    /// Low falling, grave accent.
    Huyen,
    /// High rising, acute accent.
    Sac,
    /// Dipping, hook above.
    Hoi,
    /// Broken rising, tilde.
    Nga,
    /// Low falling and glottalised, dot below.
    Nang,
}
