//! Time an onset takes when the duration model gives it too little. The sound
//! just before an onset is often a short final-stop release or closure with
//! nothing to spare, so the time comes from the earlier sounds of the same
//! record, a frame at a time from whichever is longest, so the previous vowel
//! gives most of it without being cut short.
use crate::synthesis::{score::FRAME_SECONDS, stages::duration::DurationResult};

/// Each sound that gives up time keeps at least this long.
const DONOR_MINIMUM_SECONDS: f64 = 0.03;

/// Takes up to `needed` frames from the sounds of `start`'s record before it
/// and returns how many it took. The caller adds them to the onset, so the
/// record keeps its length.
pub(super) fn take(duration: &mut DurationResult, start: usize, needed: usize) -> usize {
    let record = duration.durations[start].record_index;
    let Some(first) = (0..start).rev().take_while(|&index| duration.durations[index].record_index == record).last()
    else {
        return 0;
    };
    let minimum = (DONOR_MINIMUM_SECONDS / FRAME_SECONDS).round() as usize;
    let mut taken = 0;
    while taken < needed {
        let Some(donor) = (first..start)
            .filter(|&index| duration.durations[index].frames > minimum)
            .max_by_key(|&index| duration.durations[index].frames)
        else {
            break;
        };
        set(duration, donor, duration.durations[donor].frames - 1);
        taken += 1;
    }
    taken
}

pub(super) fn set(duration: &mut DurationResult, index: usize, frames: usize) {
    duration.durations[index].frames = frames;
    duration.durations[index].duration_seconds = frames as f64 * FRAME_SECONDS;
}
