use crate::synthesis::{
    score::{FRAME_SECONDS, PreparedPhrase},
    stages::duration::DurationResult,
    voice::{Result, VoiceError},
};

pub fn apply(phrase: &PreparedPhrase, duration: &mut DurationResult) -> Result<()> {
    duration.natural_frames = duration
        .durations
        .iter()
        .map(|phone| phone.frames)
        .collect();
    if !phrase
        .phoneme_controls
        .values()
        .any(|control| control.onset_seconds.is_some())
    {
        return Ok(());
    }
    let mut boundaries = Vec::with_capacity(duration.durations.len() + 1);
    boundaries.push(0_usize);
    for phone in &duration.durations {
        let end = boundaries
            .last()
            .copied()
            .unwrap_or(0)
            .checked_add(phone.frames)
            .filter(|value| *value <= i32::MAX as usize)
            .ok_or_else(|| VoiceError::new("Phoneme timing exceeds the model clock"))?;
        boundaries.push(end);
    }
    let total = *boundaries.last().unwrap_or(&0);
    let mut anchors = vec![(0_usize, 0_usize)];
    for (index, phone) in duration.durations.iter().enumerate() {
        let specified = phrase.phone_sources[phone.record_index][phone.phone_index]
            .and_then(|source| phrase.phoneme_controls.get(&source))
            .and_then(|control| control.onset_seconds);
        let Some(seconds) = specified else { continue };
        let position = (seconds - phrase.start_seconds) / FRAME_SECONDS;
        if !position.is_finite() || position < 0.0 || position > total as f64 {
            return Err(VoiceError::new(
                "Phoneme boundary is outside the prepared render context",
            ));
        }
        let frame = (position + f64::from_bits(0x3fdf_ffff_ffff_ffff)).trunc() as usize;
        let &(previous_index, previous_frame) = anchors.last().expect("initial anchor");
        if frame < previous_frame || (index == previous_index && frame != previous_frame) {
            return Err(VoiceError::new(
                "Manual phoneme boundaries are out of order",
            ));
        }
        if index != previous_index {
            anchors.push((index, frame));
        }
    }
    if anchors.len() == 1 {
        return Ok(());
    }
    anchors.push((duration.durations.len(), total));
    for pair in anchors.windows(2) {
        let (start_index, start_frame) = pair[0];
        let (end_index, end_frame) = pair[1];
        // Natural boundaries are already ordered. Clipping free boundaries to
        // their fixed neighbors is the smallest change that preserves order.
        // A forced early onset can shorten earlier phones, including to zero;
        // it must not silently move the requested onset or lengthen the phrase.
        boundaries[start_index] = start_frame;
        for boundary in &mut boundaries[start_index + 1..end_index] {
            *boundary = (*boundary).clamp(start_frame, end_frame);
        }
        boundaries[end_index] = end_frame;
    }
    for (phone, pair) in duration.durations.iter_mut().zip(boundaries.windows(2)) {
        phone.frames = pair[1] - pair[0];
        phone.duration_seconds = phone.frames as f64 * FRAME_SECONDS;
    }
    Ok(())
}
