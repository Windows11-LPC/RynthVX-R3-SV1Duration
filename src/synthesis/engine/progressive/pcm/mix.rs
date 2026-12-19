use super::{BLOCK, PcmStore, RenderedAudio, Result, VoiceError};

impl PcmStore {
    pub(in crate::synthesis::engine::progressive) fn mix_ready(
        &mut self,
        members: &[(&Self, [f32; 2])],
        changed: std::ops::Range<i64>,
    ) -> Result<Vec<RenderedAudio>> {
        let mut updates = Vec::new();
        let first = changed.start.max(self.clock.origin).div_euclid(BLOCK);
        let last = (changed.end.min(self.clock.end) - 1).div_euclid(BLOCK);
        for block in first..=last {
            // A seek can splice a member's already-ready head block. Re-mix
            // that replacement too, so the ensemble retains the same seam.
            crate::synthesis::execution::checkpoint()?;
            let begin = (block * BLOCK).max(self.clock.origin);
            let end = ((block + 1) * BLOCK).min(self.clock.end);
            if members.iter().any(|(m, _)| {
                let first = begin.max(m.clock.origin);
                let last = end.min(m.clock.end);
                first < last
                    && (first.div_euclid(BLOCK)..=(last - 1).div_euclid(BLOCK))
                        .any(|b| !m.block_ready(b))
            }) {
                continue;
            }
            let mut channels = [
                vec![0.0; (end - begin) as usize * self.layout.channels()],
                vec![0.0; (end - begin) as usize * self.layout.channels()],
            ];
            for (m, gain) in members {
                let first = begin.max(m.clock.origin);
                let last = end.min(m.clock.end);
                if first >= last {
                    continue;
                }
                let range = m.clock.range(first..last)?;
                let offset = (first - begin) as usize;
                for (out, source) in channels.iter_mut().zip(&m.samples) {
                    let width = self.layout.channels();
                    let source_width = m.layout.channels();
                    for frame in 0..range.len() {
                        for channel in 0..width {
                            let value = &mut out[(offset + frame) * width + channel];
                            *value += gain[channel] * source[(range.start + frame) * source_width + channel.min(source_width - 1)];
                            if !value.is_finite() {
                                return Err(VoiceError::new("Ensemble PCM contains nonfinite samples"));
                            }
                        }
                    }
                }
            }
            if let Some(audio) = self.write(begin..end, [&channels[0], &channels[1]])? {
                updates.push(audio);
            }
        }
        Ok(updates)
    }
}
