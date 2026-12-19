use super::Controls;
use crate::{
    model::Project,
    synthesis::{
        audio::{ChannelLayout, TrackGains},
        runtime::Runtime,
    },
};
use std::sync::Arc;

impl Runtime {
    /// Publish fader changes independently of synthesis and the undo transaction.
    pub fn sync_mixer(&mut self, project: &Project) {
        self.preview_effects(project);
        let solo_active = project.tracks.iter().any(|track| {
            track.mixer.get("solo").and_then(serde_json::Value::as_bool) == Some(true)
        });
        self.track_gains
            .retain(|id, _| project.tracks.iter().any(|track| track.id == *id));
        for track in &project.tracks {
            let Ok(controls) = Controls::values(&track.mixer) else {
                continue;
            };
            let gains = self
                .track_gains
                .entry(track.id)
                .or_insert_with(|| Arc::new(TrackGains::new()));
            let muted = controls.mute || (solo_active && !controls.solo);
            let for_layout = |layout| {
                if muted {
                    [0.0; 2]
                } else {
                    let (left, right) = controls.gains(layout);
                    [left as f32, right as f32]
                }
            };
            let stereo = for_layout(ChannelLayout::Stereo);
            let mono = for_layout(ChannelLayout::Mono);
            gains.set(mono, stereo);
            for voice in self.voices.values() {
                if let Some(source) = voice
                    .live
                    .as_ref()
                    .and_then(|sources| sources.get(&track.id))
                {
                    source.output_gains.set(mono, stereo);
                }
            }
            if track.is_instrument()
                && let Some(entry) = self.instruments.for_track(track)
                && let Some(output) = self.instruments.mixer.tracks.get(&track.id)
                && let Ok(config) = crate::synthesis::instruments::microphones::Configuration::read(
                    track.mixer.get("micParams"),
                    &entry.microphones,
                    entry.room.as_deref(),
                )
            {
                let mic_gains = config.stereo_gains(&output.mic_names);
                for (name, atomic) in output.mic_names.iter().zip(&output.mic_gains) {
                    atomic.set(mic_gains.get(name).copied().unwrap_or([0.0; 2]));
                }
            }
        }
    }
}
