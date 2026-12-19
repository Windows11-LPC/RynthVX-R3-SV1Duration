pub(super) fn apply(samples: &mut [f32], first: usize, total: usize, channels: usize) {
    let begin_margin = (48000f64 * 0.03 + 0.5) as usize;
    let end_margin = (48000f64 * 0.02 + 0.5) as usize;
    let begin = total.saturating_sub(begin_margin);
    let end = total.saturating_sub(end_margin);
    let width = (begin_margin - end_margin) as f32;
    let skip = begin.saturating_sub(first).min(samples.len() / channels);
    for (index, frame) in samples[skip * channels..]
        .chunks_exact_mut(channels)
        .enumerate()
    {
        let position = first + skip + index;
        let gain = end.saturating_sub(position) as f32 / width;
        for sample in frame {
            *sample *= gain;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::apply;

    #[test]
    fn fades_last_30ms_to_20ms_per_player() {
        let total = 48_000;
        let mut samples = vec![1.0_f32; 2000 * 8];
        let first = total - 2000;
        apply(&mut samples, first, total, 8);
        assert_eq!(samples[0], 1.0);
        let begin_idx = (total - 1440 - first) * 8;
        assert_eq!(samples[begin_idx], 1.0);
        let mid_idx = (total - 1200 - first) * 8;
        assert!((samples[mid_idx] - 0.5).abs() < 1e-6);
        let end_idx = (total - 960 - first) * 8;
        assert_eq!(samples[end_idx], 0.0);
        assert_eq!(samples[samples.len() - 1], 0.0);
    }
}
