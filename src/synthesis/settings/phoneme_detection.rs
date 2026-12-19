use std::path::Path;

/// Phoneme resources recognised inside a folder, by the files each format ships.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DetectedPhonemeData {
    Ai2,
    Ai,
    Flat,
    R1,
    Conversion,
}

impl DetectedPhonemeData {
    pub const ALL: [Self; 5] = [Self::Ai2, Self::Ai, Self::Flat, Self::R1, Self::Conversion];

    pub fn label(self) -> &'static str {
        match self {
            Self::Ai2 => "AI 2",
            Self::Ai => "AI",
            Self::Flat => "AI Flat",
            Self::R1 => "R1",
            Self::Conversion => "Conversion",
        }
    }

    fn signatures(self) -> &'static [&'static str] {
        match self {
            Self::Ai2 => &["phoneme-table.tsv"],
            Self::Ai => &[
                "japanese-romaji-phones.txt",
                "english-arpabet-phones.txt",
                "mandarin-xsampa-phones.txt",
            ],
            Self::Flat => &["japanese-romaji-phones.data", "english-arpabet-phones.data"],
            Self::R1 => &[
                "japanese-romaji.txt",
                "mandarin-xsampa.txt",
                "cantonese-xsampa.txt",
                "english-arpabet.txt",
                "spanish-xsampa.txt",
            ],
            Self::Conversion => &["phoneme-conversion.bin"],
        }
    }

    /// Checks the folder itself and the `clf-data2` / `clf-data` folders the resolver steps into.
    pub fn detect(folder: &Path) -> Vec<Self> {
        let candidates = [folder.to_path_buf(), folder.join("clf-data2"), folder.join("clf-data")];
        Self::ALL
            .into_iter()
            .filter(|kind| {
                candidates.iter().any(|directory| {
                    kind.signatures().iter().any(|name| directory.join(name).is_file())
                })
            })
            .collect()
    }
}
