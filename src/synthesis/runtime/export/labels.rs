use crate::synthesis::{plan::OwnerId, render_cache::PublishedOwner, score::PhoneSource};
use std::{collections::BTreeSet, fmt::Write};

const TICKS_PER_SECOND: f64 = 10_000_000.0;

pub(super) fn duration(track: u64, owners: &[PublishedOwner]) -> f64 {
    owners
        .iter()
        .filter(|owner| owner.controls.track_id == track)
        .map(|owner| {
            owner
                .audio
                .end_seconds()
                .min(owner.coverage.sample_end.0 as f64 / f64::from(owner.coverage.sample_rate))
        })
        .fold(0.0, f64::max)
}

struct Label<'a> {
    start: i64,
    end: i64,
    token: &'a str,
    source: Option<(OwnerId, PhoneSource)>,
}

pub(super) fn render(
    track: u64,
    owners: &[PublishedOwner],
    solo: &BTreeSet<u64>,
    duration_seconds: f64,
) -> Result<String, String> {
    let duration = timestamp(duration_seconds)?;
    let mut labels = Vec::new();
    let mut has_audio = false;
    for owner in owners
        .iter()
        .filter(|owner| owner.controls.track_id == track)
    {
        if owner.controls.reference_muted
            || owner
                .controls
                .mixer
                .get("mute")
                .and_then(serde_json::Value::as_bool)
                == Some(true)
            || (!solo.is_empty() && !solo.contains(&track))
        {
            continue;
        }
        let coverage = owner.coverage;
        if coverage.sample_rate == 0 || coverage.sample_end.0 < coverage.sample_start.0 {
            return Err("Invalid vocal render coverage for phoneme timing export".into());
        }
        let begin = (coverage.sample_start.0 as f64 / f64::from(coverage.sample_rate))
            .max(owner.audio.start_seconds())
            .max(0.0);
        let end = (coverage.sample_end.0 as f64 / f64::from(coverage.sample_rate))
            .min(owner.audio.end_seconds())
            .min(duration_seconds);
        if end <= begin {
            continue;
        }
        has_audio = true;
        if owner.visuals.phonemes.0.is_empty() {
            return Err("The vocal render has no phoneme timing data. Render the track again before exporting labels.".into());
        }
        for phone in owner.visuals.phonemes.0.iter() {
            if !phone.start_seconds.is_finite()
                || !phone.end_seconds.is_finite()
                || phone.end_seconds < phone.start_seconds
            {
                return Err("Invalid rendered phoneme timing".into());
            }
            if phone.token == "sil" || phone.end_seconds <= begin || phone.start_seconds >= end {
                continue;
            }
            if let Some(error) = &phone.error {
                return Err(format!(
                    "Cannot export a phoneme with a pronunciation error: {error}"
                ));
            }
            if phone.token.is_empty()
                || phone
                    .token
                    .chars()
                    .any(|c| c.is_whitespace() || c.is_control())
            {
                return Err("Phoneme labels must be nonempty and contain no whitespace or control characters".into());
            }
            let start = timestamp(phone.start_seconds.max(begin))?;
            let end = timestamp(phone.end_seconds.min(end))?;
            if end > start {
                labels.push(Label {
                    start,
                    end,
                    token: &phone.token,
                    source: phone.source.map(|source| (owner.owner.reference(), source)),
                });
            }
        }
    }
    if !has_audio {
        return Err("No rendered vocal audio is available for phoneme timing export".into());
    }
    labels.sort_by_key(|label| (label.start, label.end));
    let mut merged: Vec<Label<'_>> = Vec::new();
    for label in labels {
        if let Some(previous) = merged.last_mut() {
            if label.start <= previous.end
                && label.source.is_some()
                && label.source == previous.source
                && label.token == previous.token
            {
                previous.end = previous.end.max(label.end);
                continue;
            }
            if label.start < previous.end {
                return Err("Overlapping vocal groups cannot share one .lab phoneme sequence. Move overlapping groups to separate tracks before exporting labels.".into());
            }
        }
        merged.push(label);
    }
    let mut text = String::new();
    let mut previous_end = 0;
    for label in merged {
        if label.start > previous_end {
            writeln!(text, "{previous_end} {} sil", label.start).unwrap();
        }
        writeln!(text, "{} {} {}", label.start, label.end, label.token).unwrap();
        previous_end = label.end;
    }
    if previous_end < duration {
        writeln!(text, "{previous_end} {duration} sil").unwrap();
    }
    Ok(text)
}

fn timestamp(seconds: f64) -> Result<i64, String> {
    let ticks = (seconds * TICKS_PER_SECOND).round();
    if !ticks.is_finite() || ticks < 0.0 || ticks >= i64::MAX as f64 {
        return Err("Phoneme timing exceeds the .lab timestamp range".into());
    }
    Ok(ticks as i64)
}
