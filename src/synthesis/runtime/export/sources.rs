use super::format::ComponentExport;
use super::{ExportRequest, Runtime, mixer};
use crate::synthesis::{
    audio::{AudioLayer, ChannelLayout, OutputGains},
    instruments::DryExport,
    render_cache::PublishedOwner,
};
use std::{collections::BTreeSet, sync::Arc};

pub(super) struct ExportSources {
    pub owners: Vec<PublishedOwner>,
    pub recordings: Vec<AudioLayer>,
    dry_instruments: Vec<DryExport>,
}

impl ExportSources {
    pub fn snapshot(runtime: &Runtime, request: &ExportRequest) -> Result<Self, String> {
        let mut owners = runtime.export_owners.clone();
        if request.audio.is_none() {
            return Ok(Self {
                owners,
                recordings: Vec::new(),
                dry_instruments: Vec::new(),
            });
        }
        for owner in &mut owners {
            owner.controls.mixer = request
                .mixers
                .get(&owner.controls.track_id)
                .ok_or("Vocal export track is missing its mixer settings")?
                .clone();
        }
        let mut recordings = runtime.recordings.layers.clone();
        let split = request
            .audio
            .as_ref()
            .is_some_and(|audio| audio.components != ComponentExport::Combined);
        let includes_track = |id| {
            request
                .outputs
                .iter()
                .any(|(_, track, _)| track.is_none() || *track == Some(id))
        };
        owners.retain(|owner| includes_track(owner.controls.track_id));
        if split
            && owners.iter().any(|owner| {
                owner.controls.rocoflex
                    && !owner.controls.reference_muted
                    && mixer::morph_gains(&owner.controls.mixer, &runtime.solo_tracks).is_some()
            })
        {
            return Err("Primary/aspiration export is unavailable for Rocoflex tracks because the morph provider returns combined audio. Disable Rocoflex or select combined output.".into());
        }
        if !split {
            recordings.extend(runtime.morph_layers());
        }
        recordings.retain(|layer| includes_track(layer.track_id));
        let dry_instruments = if request.bypass_effects {
            let audible: BTreeSet<_> = recordings.iter().map(|layer| layer.track_id).collect();
            let dry = runtime
                .instruments
                .mixer
                .dry_exports(&runtime.instruments.outputs, &audible)?;
            let replaced: BTreeSet<_> = dry.iter().map(|track| track.track_id).collect();
            recordings.retain(|layer| !replaced.contains(&layer.track_id));
            dry
        } else {
            if !split {
                recordings.extend(
                    runtime
                        .effects
                        .layers()
                        .filter(|layer| includes_track(layer.track_id)),
                );
            }
            Vec::new()
        };
        let stereo_vocals: BTreeSet<_> = owners.iter()
            .filter(|owner| !owner.controls.rocoflex && owner.audio.layout() == ChannelLayout::Stereo)
            .map(|owner| owner.controls.track_id)
            .collect();
        for layer in &mut recordings {
            apply_gains(layer, request, stereo_vocals.contains(&layer.track_id))?;
        }
        Ok(Self {
            owners,
            recordings,
            dry_instruments,
        })
    }

    pub fn render_instruments(&mut self, request: &ExportRequest) -> Result<(), String> {
        for track in self.dry_instruments.drain(..) {
            let mut layers = track.render()?;
            for layer in &mut layers {
                apply_gains(layer, request, false)?;
            }
            self.recordings.extend(layers);
        }
        Ok(())
    }
}

fn apply_gains(layer: &mut AudioLayer, request: &ExportRequest, stereo_vocal: bool) -> Result<(), String> {
    let mixer = request
        .mixers
        .get(&layer.track_id)
        .ok_or("Audio export track is missing its mixer settings")?;
    let layout = if request.vocal_tracks.contains(&layer.track_id) && !stereo_vocal {
        ChannelLayout::Mono
    } else {
        layer.pan_layout()
    };
    layer.gains = mixer::export_gains(mixer, layout, request.instrument_tracks.contains(&layer.track_id))?;
    if let Some(gains) = &layer.mic_gains {
        layer.mic_gains = Some(Arc::new(OutputGains::new(gains.get())));
    }
    Ok(())
}
