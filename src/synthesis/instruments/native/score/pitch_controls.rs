//! Instrument pitch target assembly and boundary blending.

use super::Note;

pub(in crate::synthesis::instruments::native) fn targets(
    notes: &[Note],
    offset: usize,
    frames: usize,
) -> Vec<f32> {
    if notes.iter().all(|note| note.pitch_curve.is_empty()) {
        return Vec::new();
    }
    let mut sums = vec![0.0_f64; frames - offset];
    let mut weights = vec![0.0_f64; frames - offset];
    for note in notes {
        for (index, &target) in note.pitch_curve.iter().enumerate() {
            let Some(target) = target else { continue };
            let frame = note.start as i64 + index as i64 - 100;
            if frame < offset as i64 || frame >= frames as i64 {
                continue;
            }
            let frame = frame as usize;
            let weight = if frame < note.start {
                ((frame as f64 - (note.start as f64 - 100.0)) / 100.0).powi(4)
            } else if frame >= note.start + note.length {
                ((note.start + note.length + 100 - frame) as f64 / 100.0).powi(4)
            } else {
                1.0
            };
            let local = frame - offset;
            sums[local] += f64::from(target + note.pitch as f32) * weight;
            weights[local] += weight;
        }
    }
    sums.into_iter()
        .zip(weights)
        .map(|(sum, weight)| {
            if weight > 1e-5 {
                (sum / weight.max(1e-5)) as f32
            } else {
                f32::NAN
            }
        })
        .collect()
}

/// Native 31-tap raised-cosine support, summed and clamped to one. The two
/// sides retain the actual f32 constants from `73380`, including their rounding.
pub(super) fn blend(prediction: &mut [f32], targets: &[f32]) {
    const RIGHT: [f32; 16] = [
        1.0,
        0.9903926,
        0.96193975,
        0.91573477,
        0.8535533,
        0.777785,
        0.6913416,
        0.5975452,
        0.5,
        0.4024548,
        0.30865818,
        0.22221479,
        0.1464465,
        0.0842652,
        0.038060218,
        0.009607345,
    ];
    const LEFT: [f32; 15] = [
        0.9903927,
        0.9619398,
        0.9157348,
        0.8535534,
        0.7777852,
        0.69134176,
        0.59754515,
        0.5,
        0.40245488,
        0.3086583,
        0.2222149,
        0.14644662,
        0.0842652,
        0.038060248,
        0.009607375,
    ];
    let mut mask = vec![0.0_f32; prediction.len()];
    let mut corrections = vec![f32::NAN; prediction.len()];
    for (index, &target) in targets.iter().enumerate() {
        if !target.is_finite() {
            continue;
        }
        corrections[index] = target - prediction[index];
        for (delta, weight) in RIGHT.into_iter().enumerate() {
            if let Some(value) = mask.get_mut(index + delta) {
                *value += weight;
            }
        }
        for (delta, weight) in LEFT.into_iter().enumerate() {
            if let Some(before) = index.checked_sub(delta + 1) {
                mask[before] += weight;
            }
        }
    }
    let Some(first) = corrections.iter().position(|value| value.is_finite()) else {
        return;
    };
    let first_value = corrections[first];
    corrections[..first].fill(first_value);
    let mut left = first;
    while let Some(distance) = corrections[left + 1..]
        .iter()
        .position(|value| value.is_finite())
    {
        let right = left + 1 + distance;
        let start = corrections[left];
        let difference = corrections[right] - start;
        for index in left + 1..right {
            corrections[index] = (index - left) as f32 / (right - left) as f32 * difference + start;
        }
        left = right;
    }
    let last_value = corrections[left];
    corrections[left + 1..].fill(last_value);
    for ((value, correction), weight) in prediction.iter_mut().zip(corrections).zip(mask) {
        *value += weight.min(1.0) * correction;
    }
}
