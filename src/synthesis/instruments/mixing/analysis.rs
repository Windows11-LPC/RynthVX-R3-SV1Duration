use super::Track;
use std::collections::BTreeMap;

impl Track {
    pub(crate) fn effect_analysis(
        &self,
        end: i64,
    ) -> Vec<(f64, crate::synthesis::effects::analysis::Analysis)> {
        let mut points = BTreeMap::<i64, Vec<_>>::new();
        for (index, timeline) in self.analysis.iter().enumerate() {
            let gain = self.mic_weight(index);
            if gain == 0.0 {
                continue;
            }
            for (seconds, analysis) in timeline.range(end.saturating_sub(48000 * 3), end) {
                points
                    .entry((seconds * 48000.0).round() as i64)
                    .or_default()
                    .push((analysis, gain));
            }
        }
        points
            .into_iter()
            .map(|(frame, values)| {
                (
                    frame as f64 / 48000.0,
                    crate::synthesis::effects::analysis::Analysis::combine(&values),
                )
            })
            .collect()
    }
}
