pub mod a2s_model;
pub mod alignment;
pub mod note_extract;
pub mod tempo;

use crate::synthesis::audio::RenderedAudio;

pub use note_extract::{
    ExtractLanguage, ExtractNotesOptions, ExtractedNote, ExtractedScore, extract_notes_from_audio,
};
pub use tempo::{TempoAnalysis, detect_tempo, track_beats_for_bpm};

/// Downmixes interleaved `RenderedAudio` frames into a mono `f32` buffer.
pub fn to_mono(audio: &RenderedAudio) -> Vec<f32> {
    let channels = audio.layout().channels().max(1);
    let samples = audio.samples();
    if channels == 1 {
        return samples.to_vec();
    }
    let scale = 1.0 / channels as f32;
    samples
        .chunks_exact(channels)
        .map(|frame| frame.iter().sum::<f32>() * scale)
        .collect()
}

pub mod tempo_file;
