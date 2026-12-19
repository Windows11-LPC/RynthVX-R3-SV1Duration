use super::{LIVE_CHANNELS, LIVE_SAMPLE_RATE, RenderedAudio, intersection};
use std::{collections::BTreeMap, ops::Range, sync::Arc};

#[derive(Clone)]
struct Span {
    end: usize,
    audio: Option<Arc<RenderedAudio>>,
    source_start: usize,
}

#[derive(Clone, Default)]
pub(in crate::synthesis::runtime) struct ReadySpans {
    spans: BTreeMap<usize, Span>,
}

impl ReadySpans {
    pub(in crate::synthesis::runtime) fn insert_audio(
        &mut self,
        audio: Arc<RenderedAudio>,
        coverage: &Range<usize>,
    ) -> Result<Range<usize>, String> {
        if audio.sample_rate() != LIVE_SAMPLE_RATE {
            return Err(format!(
                "Realtime mixing requires 48000 Hz PCM; received {} Hz",
                audio.sample_rate()
            ));
        }
        let origin = (audio.start_seconds() * f64::from(LIVE_SAMPLE_RATE)).round();
        if !origin.is_finite() || origin < 0.0 || origin >= isize::MAX as f64 {
            return Err("PCM start position exceeds the address range".into());
        }
        let origin = origin as usize;
        let end = origin
            .checked_add(audio.frames())
            .ok_or("PCM end position overflow")?;
        let range = intersection(&(origin..end), coverage);
        if !range.is_empty() {
            self.replace(
                range.clone(),
                Span {
                    end: range.end,
                    audio: Some(audio),
                    source_start: range.start - origin,
                },
            );
        }
        Ok(range)
    }

    pub(in crate::synthesis::runtime) fn insert_silence(&mut self, range: Range<usize>) {
        if !range.is_empty() {
            self.replace(
                range.clone(),
                Span {
                    end: range.end,
                    audio: None,
                    source_start: 0,
                },
            );
        }
    }

    fn replace(&mut self, range: Range<usize>, span: Span) {
        let first = self
            .spans
            .range(..=range.start)
            .next_back()
            .filter(|(_, span)| span.end > range.start)
            .map_or(range.start, |(start, _)| *start);
        let keys = self
            .spans
            .range(first..range.end)
            .map(|(key, _)| *key)
            .collect::<Vec<_>>();
        for start in keys {
            let old = self
                .spans
                .remove(&start)
                .expect("collected span remains present");
            if start < range.start {
                self.spans.insert(
                    start,
                    Span {
                        end: range.start,
                        ..old.clone()
                    },
                );
            }
            if old.end > range.end {
                self.spans.insert(
                    range.end,
                    Span {
                        source_start: old.source_start + range.end - start,
                        ..old
                    },
                );
            }
        }
        self.spans.insert(range.start, span);
    }

    fn intersecting(&self, range: Range<usize>) -> impl Iterator<Item = (usize, &Span)> {
        let start = self
            .spans
            .range(..=range.start)
            .next_back()
            .filter(|(_, span)| span.end > range.start)
            .map_or(range.start, |(start, _)| *start);

        self.spans
            .range(start..range.end.max(start))
            .map(|(start, span)| (*start, span))
    }

    pub(in crate::synthesis::runtime) fn first_missing(&self, range: Range<usize>) -> Option<usize> {
        let mut cursor = range.start;
        for (start, span) in self.intersecting(range.clone()) {
            if cursor < start {
                break;
            }
            cursor = cursor.max(span.end);
            if cursor >= range.end {
                return None;
            }
        }
        (cursor < range.end).then_some(cursor)
    }

    pub(super) fn has_audio(&self, range: Range<usize>) -> bool {
        self.intersecting(range)
            .any(|(_, span)| span.audio.is_some())
    }

    pub(in crate::synthesis::runtime) fn has_stereo(&self) -> bool {
        self.spans.values().any(|span| span.audio.as_ref().is_some_and(|audio| audio.layout() == crate::synthesis::audio::ChannelLayout::Stereo))
    }

    pub(super) fn mix_into(&self, range: &Range<usize>, output: &mut [f32], stereo: bool) {
        for (start, span) in self.intersecting(range.clone()) {
            let Some(audio) = &span.audio else {
                continue;
            };
            let overlap = intersection(&(start..span.end), range);
            let source_start = span.source_start + overlap.start - start;
            let output_start = overlap.start - range.start;
            let frames = overlap.end - overlap.start;
            let channels = audio.layout().channels();
            let gain = if stereo && channels == 1 { std::f32::consts::FRAC_1_SQRT_2 } else { 1.0 };
            let input =
                &audio.samples()[source_start * channels..(source_start + frames) * channels];
            let destination =
                &mut output[output_start * LIVE_CHANNELS..(output_start + frames) * LIVE_CHANNELS];
            for (input, output) in input
                .chunks_exact(channels)
                .zip(destination.as_chunks_mut::<2>().0)
            {
                output[0] += input[0] * gain;
                output[1] += input[channels - 1] * gain;
            }
        }
    }

    pub(in crate::synthesis::runtime) fn mix_stems(&self, range: &Range<usize>, primary:&mut [[f32;4]], aspiration:&mut [[f32;4]], layout: crate::synthesis::audio::ChannelLayout) {
        for (start,span) in self.intersecting(range.clone()) {
            let Some(audio)=&span.audio else{continue};
            let overlap=intersection(&(start..span.end),range);
            let source=span.source_start+overlap.start-start;
            let target=overlap.start-range.start;
            let gain = if layout == crate::synthesis::audio::ChannelLayout::Stereo && audio.layout() == crate::synthesis::audio::ChannelLayout::Mono {
                std::f32::consts::FRAC_1_SQRT_2
            } else {
                1.0
            };
            for i in 0..overlap.end-overlap.start {
                let [p,a]=audio.voice_sample(source+i);
                let p=crate::synthesis::effects::voice::encode_stereo(p.map(|value| value * gain));
                let a=crate::synthesis::effects::voice::encode_stereo(a.map(|value| value * gain));
                for c in 0..4 {primary[target+i][c]+=p[c];aspiration[target+i][c]+=a[c];}
            }
        }
    }
}
