use crate::{
    model::Extra,
    synthesis::audio::{AudioFileFormat, ChannelLayout, WaveFormat},
};
use std::path::{Path, PathBuf};

pub(super) struct AudioExport {
    pub format: WaveFormat,
    pub file_format: AudioFileFormat,
    pub converter: Option<PathBuf>,
    pub components: ComponentExport,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum AudioPart {
    Combined,
    Primary,
    Aspiration,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ComponentExport {
    Combined,
    Separate,
    Primary,
    Aspiration,
}

impl ComponentExport {
    pub fn parts(self) -> &'static [(AudioPart, &'static str)] {
        match self {
            Self::Combined => &[(AudioPart::Combined, "")],
            Self::Separate => &[
                (AudioPart::Primary, "-primary"),
                (AudioPart::Aspiration, "-aspiration"),
            ],
            Self::Primary => &[(AudioPart::Primary, "-primary")],
            Self::Aspiration => &[(AudioPart::Aspiration, "-aspiration")],
        }
    }
}

impl AudioExport {
    pub fn read(config: &Extra, converter: Option<&Path>) -> Result<Self, String> {
        let file_format = AudioFileFormat::from_id(
            config
                .get("audioFormat")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("wav"),
        )?;
        let number = |key: &str| {
            config
                .get(key)
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(0)
        };
        let sample_rate = number("sampleRate");
        let bit_depth = number("bitDepth");
        if ![44100, 48000, 96000].contains(&sample_rate) || ![16, 24, 32].contains(&bit_depth) {
            return Err("Select a valid sample rate and bit depth".into());
        }
        if file_format == AudioFileFormat::Flac && bit_depth == 32 {
            return Err("Select 16-bit or 24-bit for FLAC".into());
        }
        if (file_format == AudioFileFormat::Opus && sample_rate != 48000)
            || (file_format == AudioFileFormat::Mp3 && sample_rate > 48000)
        {
            return Err("Select a sample rate supported by this file format".into());
        }
        let layout = match number("numChannels") {
            1 => ChannelLayout::Mono,
            2 => ChannelLayout::Stereo,
            _ => return Err("Select a valid channel count".into()),
        };
        let components = match config
            .get("aspirationFormat")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("noAspiration")
        {
            "noAspiration" => ComponentExport::Combined,
            "separateAspiration" => ComponentExport::Separate,
            "onlyMain" => ComponentExport::Primary,
            "onlyAspiration" => ComponentExport::Aspiration,
            _ => return Err("Select a valid aspiration output mode".into()),
        };
        Ok(Self {
            components,
            converter: file_format.converter(converter)?,
            file_format,
            format: WaveFormat {
                sample_rate: sample_rate as u32,
                layout,
                bit_depth: bit_depth as u16,
            },
        })
    }
}
