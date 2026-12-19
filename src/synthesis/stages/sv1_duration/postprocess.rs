use std::collections::VecDeque;

use crate::synthesis::{
    stages::duration::{DurationRecord, PhoneDuration},
    voice::{PreparedTree, Result, VoiceError},
};

use super::frontend;

pub(super) fn execute(
    tree: &PreparedTree,
    frontend: usize,
    records: &[DurationRecord],
    scalars: &[f32],
    scales: Option<&[f32]>,
) -> Result<(Vec<PhoneDuration>, Vec<f64>)> {
    if scales.is_some_and(|scales| scales.len() != scalars.len()
        || scales.iter().any(|scale| !scale.is_finite() || *scale < 0.0))
    {
        return Err(VoiceError::new("SV1 duration scales differ from the phoneme timeline"));
    }
    let normalizer = tree.range_normalizer(tree.node(frontend)?.children[3])?;
    let mut values = vec![0.0; scalars.len()];
    normalizer
        .denormalize(scalars, &mut values)
        .map_err(|error| VoiceError::new(error.to_string()))?;
    let mut result = Vec::with_capacity(scalars.len());
    let mut record_seconds = Vec::with_capacity(records.len());
    let mut pending_linked = VecDeque::new();
    let mut cursor = 0_usize;
    let mut carry = 0.0_f64;
    for (record_index, record) in records.iter().enumerate() {
        let (_, seconds) = frontend::timing(record)?;
        let count = record.phones.len();
        let end = cursor
            .checked_add(count)
            .filter(|end| *end <= values.len())
            .ok_or_else(|| VoiceError::new("SV1 duration scalar count differs from its records"))?;
        let predictions = &mut values[cursor..end];
        let first_phone = cursor;
        cursor = end;
        if predictions.is_empty() {
            let share = pending_linked
                .pop_front()
                .unwrap_or_else(|| borrow_onset(seconds, &[], &[], &mut carry));
            record_seconds.push(share);
            continue;
        }
        pending_linked.clear();

        for value in predictions.iter_mut() {
            *value = value.exp();
        }
        let sum = predictions.iter().fold(0.0_f32, |sum, value| sum + value);
        if !sum.is_finite() || sum <= 0.0 {
            return Err(VoiceError::new(
                "SV1 duration prediction cannot be normalized",
            ));
        }
        let reciprocal = sum.recip();
        let mut seconds_by_phone: Vec<_> = predictions
            .iter()
            .map(|value| f64::from((f64::from(*value * reciprocal) * seconds) as f32))
            .collect();
        if let Some(scales) = scales {
            for (seconds, &scale) in seconds_by_phone.iter_mut().zip(&scales[first_phone..end]) {
                if scale != 1.0 { *seconds *= f64::from(scale); }
            }
        }
        let classes = record
            .phones
            .iter()
            .map(|phone| {
                tree.resolve_phone_alphabet(&phone.language, &phone.token,phone.xsampa)
                    .map(|phone| phone.source_class)
            })
            .collect::<Result<Vec<_>>>()?;
        let target = borrow_onset(seconds, &seconds_by_phone, &classes, &mut carry);
        let (host_share, linked_shares) =
            partition_linked_durations(target, seconds, &record.linked_durations_seconds);
        record_seconds.push(host_share);
        pending_linked.extend(linked_shares);
        redistribute(&mut seconds_by_phone, &classes, target)?;
        result.extend(seconds_by_phone.into_iter().enumerate().map(
            |(phone_index, duration_seconds)| PhoneDuration {
                record_index,
                phone_index,
                duration_seconds,
                frames: 0,
            },
        ));
    }
    if cursor != values.len() {
        return Err(VoiceError::new(
            "SV1 duration has surplus scalar predictions",
        ));
    }
    if let Some(first) = records.first() {
        assign_phone_frames(&mut result, frontend::timing(first)?.0)?;
    }
    Ok((result, record_seconds))
}

fn assign_phone_frames(phones: &mut [PhoneDuration], step: f64) -> Result<()> {
    let reciprocal_step = f64::from(1.0_f32 / step as f32);
    let mut accumulated = 0.0;
    let mut previous = 0_usize;
    for phone in phones {
        accumulated += phone.duration_seconds;
        let boundary = (accumulated * reciprocal_step).round();
        if !boundary.is_finite() || boundary < 0.0 || boundary >= f64::from(i32::MAX) {
            return Err(VoiceError::new(
                "SV1 acoustic phone boundary exceeds its frame range",
            ));
        }
        let end = (boundary as usize).max(previous + 1);
        phone.frames = end - previous;
        previous = end;
    }
    Ok(())
}

/// Splits a host duration record's derived `target` across itself and its linked sustains.
fn partition_linked_durations(target: f64, total_seconds: f64, linked: &[f64]) -> (f64, Vec<f64>) {
    if linked.is_empty() {
        return (target, Vec::new());
    }
    let linked_total: f64 = linked.iter().sum();
    if target >= linked_total {
        return (target - linked_total, linked.to_vec());
    }
    if total_seconds > 0.0 {
        let scale = target / total_seconds;
        let shares: Vec<f64> = linked.iter().map(|&seconds| seconds * scale).collect();
        let host = (target - shares.iter().sum::<f64>()).max(0.0);
        return (host, shares);
    }
    (0.0, vec![0.0; linked.len()])
}

fn borrow_onset(seconds: f64, phones: &[f64], classes: &[Option<&str>], carry: &mut f64) -> f64 {

    let mut target = seconds;
    if *carry > 0.0 {
        if seconds <= *carry * 4.0 {
            *carry += seconds * -0.25;
            target = seconds * 0.75;
        } else {
            target -= *carry;
            *carry = 0.0;
        }
    }
    if classes.ends_with(&[Some("stop"), Some("semivowel")]) {
        let borrowed = phones[phones.len() - 1] * 0.5;
        target += borrowed;
        *carry += borrowed;
    }
    target
}

fn redistribute(phones: &mut [f64], classes: &[Option<&str>], target: f64) -> Result<()> {
    let sustained =
        |class: Option<&str>| matches!(class, Some("vowel" | "diphthong" | "coda" | "silence"));
    let (mut sustained_sum, mut other_sum) = (0.0, 0.0);
    for (&seconds, &class) in phones.iter().zip(classes) {
        if sustained(class) {
            sustained_sum += seconds;
        } else {
            other_sum += seconds;
        }
    }
    let reserved = (target * 0.3).max(target - other_sum);
    let other_target = target - if sustained_sum == 0.0 { 0.0 } else { reserved };
    for (seconds, &class) in phones.iter_mut().zip(classes) {
        let (target, sum) = if sustained(class) {
            (reserved, sustained_sum)
        } else {
            (other_target, other_sum)
        };
        *seconds = if sum > 0.0 { target * *seconds / sum } else { 0.0 };
    }
    let sum: f64 = phones.iter().sum();
    if !sum.is_finite() || sum <= 0.0 {
        return Err(VoiceError::new(
            "SV1 phone class duration allocation is invalid",
        ));
    }
    let pairs = phones.len() & !1;
    for (index, seconds) in phones.iter_mut().enumerate() {

        *seconds = if index < pairs {
            *seconds * (target / sum)
        } else {
            (*seconds * target) * sum.recip()
        };
        if !seconds.is_finite() || *seconds < 0.0 {
            return Err(VoiceError::new(
                "SV1 phone duration is not finite and nonnegative",
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assign_phone_frames_rounds_cumulative_boundaries() {
        let mut phones = vec![
            PhoneDuration {
                record_index: 0,
                phone_index: 0,
                duration_seconds: 16.400,
                frames: 0,
            },
            PhoneDuration {
                record_index: 0,
                phone_index: 1,
                duration_seconds: 0.088,
                frames: 0,
            },
        ];
        assign_phone_frames(&mut phones, f64::from(0.005_f32)).unwrap();
        assert_eq!(phones.iter().map(|p| p.frames).sum::<usize>(), 3298);
    }

    #[test]
    fn partition_linked_durations_conserves_target_without_double_counting() {
        let linked = [0.30, 0.25];
        let (host, shares) = partition_linked_durations(0.95, 0.90, &linked);
        assert!((host - 0.40).abs() < 1e-12);
        assert_eq!(shares, linked);
        assert!((host + shares.iter().sum::<f64>() - 0.95).abs() < 1e-12);

        let (scaled_host, scaled_shares) = partition_linked_durations(0.45, 0.90, &linked);
        assert!(scaled_host >= 0.0 && scaled_shares.iter().all(|&s| s >= 0.0));
        assert!((scaled_host + scaled_shares.iter().sum::<f64>() - 0.45).abs() < 1e-12);
    }
}
