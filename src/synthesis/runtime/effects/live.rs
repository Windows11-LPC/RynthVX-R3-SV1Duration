use super::super::mixer::live::spans::ReadySpans;
use super::{Effects, Source};
use crate::{
    model::Project,
    synthesis::{
        audio::effects::{VoiceEffects, VoiceInput},
        audio::ChannelLayout,
        effects::Configuration,
        plan::OwnerId,
    },
};
use std::{collections::BTreeMap, ops::Range, sync::Arc};

struct DryInput {
    sources: Vec<(Range<usize>, ReadySpans)>,
    end: usize,
    layout: ChannelLayout,
}

impl VoiceInput for DryInput {
    fn end_frame(&self) -> usize {
        self.end
    }

    fn fill(&self, start: usize, primary: &mut [[f32; 4]], aspiration: &mut [[f32; 4]]) -> usize {
        let mut end = start.saturating_add(primary.len()).min(self.end);
        for (coverage, source) in &self.sources {
            let overlap = start.max(coverage.start)..end.min(coverage.end);
            if !overlap.is_empty()
                && let Some(missing) = source.first_missing(overlap)
            {
                end = end.min(missing);
            }
        }
        let ready = end.saturating_sub(start);
        let range = start..end;
        for (coverage, source) in &self.sources {
            if coverage.start < end && start < coverage.end {
                source.mix_stems(&range, &mut primary[..ready], &mut aspiration[..ready], self.layout);
            }
        }
        ready
    }
}

impl Effects {
    pub(super) fn live_input(
        &self,
        sources: &BTreeMap<OwnerId, Source>,
        end: usize,
    ) -> Arc<dyn VoiceInput> {
        Arc::new(DryInput {
            sources: sources
                .iter()
                .map(|(id, source)| (source.range.clone(), self.inputs[id].ready.clone()))
                .collect(),
            end,
            layout: if sources.values().any(|source| source.layout == ChannelLayout::Stereo) {
                ChannelLayout::Stereo
            } else {
                ChannelLayout::Mono
            },
        })
    }

    pub(super) fn publish_live_inputs(&mut self) {
        for track in self.tracks.values_mut().filter(|track| track.input_dirty) {
            let input = DryInput {
                sources: track
                    .sources
                    .iter()
                    .map(|(id, source)| (source.range.clone(), self.inputs[id].ready.clone()))
                    .collect(),
                end: track.range.end,
                layout: track.live.pan_layout,
            };
            track.live.publish(Arc::new(input));
            track.input_dirty = false;
        }
    }

    pub fn playback(&self) -> impl Iterator<Item = VoiceEffects> + '_ {
        self.tracks
            .values()
            .filter(|track| track.error.is_none())
            .map(|track| track.live.clone())
    }
}

impl super::Runtime {
    pub(in crate::synthesis::runtime) fn preview_effects(&self, project: &Project) {
        for track in &project.tracks {
            if let Some(output) = self.effects.tracks.get(&track.id)
                && let Some(parameters) = track.mixer.get("fxParams")
                && let Ok(configuration) = Configuration::read(parameters)
            {
                output.live.configure(&configuration);
            }
        }
    }
}
