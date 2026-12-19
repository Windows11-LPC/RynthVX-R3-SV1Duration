use super::super::Runtime;
use crate::synthesis::effects::analysis::Analysis;

impl Runtime {
    pub fn effect_spectrum(&self, track: u64) -> Option<std::sync::Arc<[f32; crate::synthesis::effects::analysis::SPECTRUM_BINS]>> {
        self.effects.tracks.get(&track)?.live.spectrum()
    }

    pub fn effect_analysis(&self, track: u64) -> Vec<(f64, Analysis)> {
        let Some(seconds) = self.playback_clock(true) else {
            return Vec::new();
        };
        let end = (seconds * 48000.0) as i64;
        if let Some(track) = self.effects.tracks.get(&track) {
            return track.analysis.range(end.saturating_sub(48000 * 3), end);
        }
        self.instruments
            .mixer
            .tracks
            .get(&track)
            .map(|track| track.effect_analysis(end))
            .unwrap_or_default()
    }

    pub fn effect_compressor_history(&self, track: u64) -> Vec<(f64, crate::synthesis::effects::analysis::CompressorMeter)> {
        if let Some(seconds) = self.playback_clock(true)
            && let Some(effects) = self.effects.tracks.get(&track)
        {
            let end = (seconds * 48000.0) as i64;
            if let Some(history) = effects.live.compressor_history(end.saturating_sub(48000 * 3), end)
                && !history.is_empty()
            {
                return history;
            }
        }
        self.effect_analysis(track).into_iter().map(|(time, sample)| (time, crate::synthesis::effects::analysis::CompressorMeter {
            input_db: sample.input_db,
            gain_db: sample.gain_db,
        })).collect()
    }
}
