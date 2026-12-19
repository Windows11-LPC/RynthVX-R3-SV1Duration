use super::{TempoAnalysis, detect_tempo};
use crate::synthesis::audio::RenderedAudio;
use std::path::Path;

pub fn analyze(path: &Path, range: Option<(f64, f64)>) -> Result<TempoAnalysis, String> {
    let asset = crate::synthesis::instrumental::load(path)?;
    analyze_audio(&asset.audio, range)
}

pub fn analyze_audio(
    audio: &RenderedAudio,
    range: Option<(f64, f64)>,
) -> Result<TempoAnalysis, String> {
    let Some((begin, end)) = range else {
        return Ok(detect_tempo(audio, 0.0));
    };
    if !begin.is_finite() || !end.is_finite() || begin < 0.0 || end <= begin {
        return Err("Invalid audio tempo range".into());
    }
    let rate = f64::from(audio.sample_rate());
    let first = ((begin * rate).round() as usize).min(audio.frames());
    let last = ((end * rate).round() as usize).min(audio.frames());
    let channels = audio.layout().channels();
    let segment = RenderedAudio::new(
        audio.sample_rate(),
        0.0,
        audio.layout(),
        audio.samples()[first * channels..last * channels].to_vec(),
    )
    .map_err(|error| error.to_string())?;
    Ok(detect_tempo(&segment, begin))
}
