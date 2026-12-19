/// One model vocabulary row: (feature channel, R3 articulation id, feature value).
pub type Row = (usize, u32, f32);

/// Articulation vocabularies of an instrument model.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Vocabularies {
    /// Channel count fallback when `pitch_channels` or `latent_channels` are omitted.
    #[serde(default = "Vocabularies::default_main_channels")]
    pub main_channels: usize,
    /// Pitch encoder articulation channel width (`21` on v100/v101b1, wider on v101).
    #[serde(default)]
    pub pitch_channels: usize,
    /// Latent encoder articulation channel width (`21` on v100/v101b1, wider on v101).
    #[serde(default)]
    pub latent_channels: usize,
    /// Pitch encoder articulation vocabulary (timbre-only techniques excluded).
    pub pitch: Vec<Row>,
    /// Latent encoder articulation vocabulary (all supported techniques).
    pub latent: Vec<Row>,
    /// 16-channel vocabulary of the auxiliary timing and articulation models.
    pub auxiliary: Vec<Row>,
}

impl Default for Vocabularies {
    fn default() -> Self {
        Self {
            main_channels: Self::MAIN_CHANNELS,
            pitch_channels: Self::MAIN_CHANNELS,
            latent_channels: Self::MAIN_CHANNELS,
            pitch: Vec::new(),
            latent: Vec::new(),
            auxiliary: Vec::new(),
        }
    }
}

impl Vocabularies {
    pub const MAIN_CHANNELS: usize = 21;
    pub const AUXILIARY_CHANNELS: usize = 16;

    const fn default_main_channels() -> usize {
        Self::MAIN_CHANNELS
    }

    pub fn main_channels(&self) -> usize {
        if self.main_channels == 0 {
            Self::MAIN_CHANNELS
        } else {
            self.main_channels
        }
    }

    pub fn pitch_channels(&self) -> usize {
        if self.pitch_channels == 0 {
            self.main_channels()
        } else {
            self.pitch_channels
        }
    }

    pub fn latent_channels(&self) -> usize {
        if self.latent_channels == 0 {
            self.main_channels()
        } else {
            self.latent_channels
        }
    }

    /// R3 articulation names any of the model inputs accepts.
    pub fn supported(&self) -> Vec<String> {
        let rows: Vec<_> = self.pitch.iter().chain(&self.latent).chain(&self.auxiliary).collect();
        NAMES.iter().filter(|(_, ids)| rows.iter().any(|(_, id, _)| ids.contains(id)))
            .map(|(n, _)| (*n).to_owned()).collect()
    }
}

/// R3 note articulation names, as stored in SVP `articulations`, and their model ids.
/// Dropdown defaults (Open, Senza Sordino, Center) carry no model id.
const NAMES: [(&str, &[u32]); 26] = [
    ("Slur", &[0]), ("Accent", &[2]), ("Staccato", &[4]), ("Tenuto", &[5]), ("Fall", &[6]),
    ("Arco", &[8, 7]), ("Stopped", &[10]), ("Pizz.", &[11]),
    ("Trill Major", &[15]), ("Trill Minor", &[16]), ("Tremolo", &[17]), ("Portamento", &[20]),
    ("Breath", &[21]), ("Harmonics", &[22]), ("Bridge", &[23]), ("Fingerb.", &[24]),
    ("Scoop", &[25]), ("Doit", &[26]), ("Straight", &[27]), ("Cup", &[28]), ("Stem", &[29]),
    ("Con Sordino", &[30]), ("C. Legno", &[31]),
    ("Open", &[]), ("Senza Sordino", &[]), ("Center", &[]),
];

pub fn ids(name: &str) -> Result<&'static [u32], String> {
    NAMES.iter().find(|(n, _)| *n == name).map(|(_, ids)| *ids)
        .ok_or_else(|| format!("Unsupported instrument articulation: {name}"))
}

pub fn name(id: u32) -> Option<&'static str> {
    NAMES.iter().find(|(_, ids)| ids.contains(&id)).map(|(n, _)| *n)
}

pub fn validate(names: &[String]) -> Result<(), String> {
    names.iter().try_for_each(|name| ids(name).map(drop))
}

/// Encodes note articulations into `channels` feature columns through a model vocabulary.
/// Articulations the vocabulary lacks contribute nothing, as in R3.
pub fn features(names: &[String], vocabulary: &[Row], channels: usize) -> Result<Vec<f32>, String> {
    let mut result = vec![0.0; channels];
    for name in names {
        for id in ids(name)? {
            for &(channel, _, value) in vocabulary.iter().filter(|row| row.1 == *id) {
                *result.get_mut(channel).ok_or("Instrument articulation channel out of range")? = value;
            }
        }
    }
    Ok(result)
}
