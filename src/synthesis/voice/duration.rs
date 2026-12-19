use super::{PreparedTree, PreparedVoice, Result, VoiceError, VoiceFamily};
use crate::synthesis::stages::duration::{
    DurationResult, DurationStage, frontend, provider,
};

impl PreparedVoice {
    pub fn uses_independent_timing(&self) -> bool {
        self.family == VoiceFamily::Sv2
            && !self
                .files
                .iter()
                .flat_map(|file| &file.trees)
                .any(|model| model.role == "duration")
    }

    pub fn phoneme_model(&self) -> Result<&PreparedTree> {
        self.model(if self.uses_independent_timing() {
            "f0"
        } else {
            "duration"
        })
    }

    pub(crate) fn predict_sv2_duration(
        &self,
        phrase: &crate::synthesis::score::PreparedPhrase,
        seeds: &[u32],
        identity: Option<u64>,
        control: f32,
    ) -> Result<DurationResult> {
        if self.uses_independent_timing() {
            let tree = self.phoneme_model()?;
            let mut filtered = phrase.clone();
            for (record, sources) in filtered.records.iter_mut().zip(&mut filtered.phone_sources) {
                *sources = record.phones.iter().zip(sources.iter())
                    .filter(|(phone, _)| !phone.separator).map(|(_, source)| *source).collect();
                record.phones.retain(|phone| !phone.separator);
            }
            for note in &mut filtered.provider_source { note.phones.retain(|phone| !phone.separator); }
            let result = match predict_with_sv1_duration(tree, &filtered.records)? {
                Some(result) => result,
                None => provider::predict(tree, &filtered, seeds, control)?,
            };
            return crate::synthesis::stages::duration::separators::restore(tree, &phrase.records, result);
        }
        let records = &phrase.records;
        let tree = self.model("duration")?;
        let identity = identity
            .ok_or_else(|| VoiceError::new("This voice requires its model identity condition"))?;
        let mut result = DurationStage::prepare(tree, identity, self.speaker)?
            .predict_explicit_seeded(records, seeds)?;
        if control != 0.0 {
            result.durations =
                frontend::postprocess_controlled(tree, records, &result.prediction, control)?;
        }
        Ok(result)
    }
}

/// Experimental fallback: reuse an original SV1 (Flat) duration model for R3
/// voices that would otherwise need the optional wasm duration predictor.
/// The model is read from `<RynthV>/models/duration/sv1_duration.dnni`.
fn predict_with_sv1_duration(
    voice_tree: &PreparedTree,
    records: &[crate::synthesis::stages::duration::DurationRecord],
) -> Result<Option<DurationResult>> {
    let directory = crate::synthesis::duration_models::directory().map_err(VoiceError::new)?;
    let path = directory.join("sv1_duration.dnni");
    let path = if path.is_file() {
        path
    } else if let Some(bundled) = crate::synthesis::duration_models::bundled_sv1_model() {
        bundled
    } else {
        return Ok(None);
    };
    let bytes = std::fs::read(&path)?;
    let model = PreparedTree::prepare_embedded(&bytes)?;
    let stage = crate::synthesis::stages::sv1_duration::Sv1DurationStage::prepare(&model)?;
    // v205's new phonemes / languages are absent from the SV1 duration table.
    // Give them the closest SV1 proxy phone of the same source class so the
    // duration model predicts a plausible length instead of a silence fallback.
    let proxied = sv1_proxy_records(voice_tree, &model, records);
    let mut result = stage.predict_explicit(&proxied)?.result;
    refit_sv1_phone_frames(&proxied, &mut result)?;
    let count = result.prediction.phones.len();
    if result.prediction.impulse_values.len() != count {
        result.prediction.impulse_values = vec![0.0; count];
    }
    if result.prediction.impulse_positions.len() != count {
        result.prediction.impulse_positions = vec![0.5; count];
    }
    // SV1's duration pool predates v205 (e.g. numbered breaths / new languages).
    // Phones missing from its table are predicted through the silence fallback;
    // keep the timing but do not let the Sv2 acoustic stage reject the phrase.
    for phone in &mut result.prediction.phones {
        phone.used_silence_fallback = false;
    }
    Ok(Some(result))
}

/// Map a phone the SV1 duration pool does not know onto a Japanese proxy of
/// the same source class (v205 adds French/German/Portuguese/Italian/Korean
/// and new breath symbols). Only the duration timing sees the proxy; the
/// Sv2 f0 / timbre / vocoder stages keep the real v205 phoneme.
fn sv1_proxy_phone(token: &str, class: Option<&str>) -> (&'static str, &'static str) {
    if token.starts_with("br") || token.starts_with("brl") {
        return ("japanese-romaji", "br");
    }
    if token.starts_with("cl") {
        return ("japanese-romaji", "cl");
    }
    let proxy = match class {
        Some("vowel") | Some("diphthong") => "a",
        Some("stop") => "t",
        Some("affricate") => "ts",
        Some("fricative") => "s",
        Some("aspirate") => "h",
        Some("nasal") => "n",
        Some("liquid") => "r",
        Some("semivowel") => "w",
        Some("silence") => "sil",
        Some("breath") => "br",
        _ => "a",
    };
    ("japanese-romaji", proxy)
}

/// Clone the duration records, replacing only phones the SV1 duration tree
/// cannot resolve (missing language or phoneme) with a proxy phone that is
/// present in its Japanese table. Known phones are left untouched.
fn sv1_proxy_records(
    voice_tree: &PreparedTree,
    duration_tree: &PreparedTree,
    records: &[crate::synthesis::stages::duration::DurationRecord],
) -> Vec<crate::synthesis::stages::duration::DurationRecord> {
    let mut out = records.to_vec();
    for (record_index, record) in out.iter_mut().enumerate() {
        let originals = &records[record_index].phones;
        for (phone_index, phone) in record.phones.iter_mut().enumerate() {
            let original = &originals[phone_index];
            let known = duration_tree
                .resolve_phone_alphabet(&original.language, &original.token, original.xsampa)
                .ok()
                .is_some_and(|resolved| !resolved.used_silence_fallback);
            if known {
                continue;
            }
            let class = voice_tree
                .resolve_phone_alphabet(&original.language, &original.token, original.xsampa)
                .ok()
                .and_then(|resolved| resolved.source_class.map(str::to_owned));
            let (language, token) = sv1_proxy_phone(&original.token, class.as_deref());
            phone.language = language.to_owned();
            phone.token = token.to_owned();
            phone.xsampa = false;
        }
    }
    out
}

/// SV1 rounds phone boundaries cumulatively across all records, so once note
/// durations are not exact multiples of the 5 ms hop a record can end up one
/// frame away from the F0 note frame count (for example at 194 BPM). Re-fit
/// each record's phone frames to the exact frame total the Sv2 F0 stage will
/// lay out for that note, keeping the SV1-predicted proportions.
fn refit_sv1_phone_frames(
    records: &[crate::synthesis::stages::duration::DurationRecord],
    result: &mut DurationResult,
) -> Result<()> {
    use crate::synthesis::stages::duration::frontend::part_boundary;
    let mut cursor = 0usize;
    for record in records {
        let count = record.phones.len();
        let end = cursor + count;
        if end > result.durations.len() {
            return Err(VoiceError::new(
                "SV1 duration phone count differs from its records",
            ));
        }
        if count == 0 {
            cursor = end;
            continue;
        }
        let step = record.note.hop_samples / f64::from(record.note.sample_rate);
        if !step.is_finite() || step <= 0.0 {
            return Err(VoiceError::new("Invalid SV1 duration frame step"));
        }
        let note_frames = record.note.duration_seconds / step;
        let start = part_boundary(note_frames, record.part_index, record.parts);
        let stop = part_boundary(note_frames, record.part_index + 1, record.parts);
        let linked: f64 = record.linked_durations_seconds.iter().sum();
        let target_seconds = (stop - start) * step + linked;
        let target_frames_f = target_seconds / step;
        if !target_frames_f.is_finite() || target_frames_f < 0.0 {
            return Err(VoiceError::new("Invalid SV1 duration record frame total"));
        }
        let target_frames = target_frames_f.round() as usize;
        if target_frames < count {
            return Err(VoiceError::new(
                "SV1 duration record has fewer frames than phones",
            ));
        }
        let slice = &mut result.durations[cursor..end];
        let weights: Vec<f64> = slice
            .iter()
            .map(|phone| {
                if phone.duration_seconds.is_finite() && phone.duration_seconds > 0.0 {
                    phone.duration_seconds
                } else {
                    0.0
                }
            })
            .collect();
        let total_weight: f64 = weights.iter().sum();
        let mut frames = vec![1usize; count];
        let remaining = target_frames - count;
        if remaining > 0 {
            if total_weight.is_finite() && total_weight > 0.0 {
                let mut allocated = 0usize;
                let mut fractional: Vec<(f64, usize)> = Vec::with_capacity(count);
                for (index, weight) in weights.iter().enumerate() {
                    let exact = weight / total_weight * remaining as f64;
                    let floor = exact.floor() as usize;
                    frames[index] += floor;
                    allocated += floor;
                    fractional.push((exact - floor as f64, index));
                }
                fractional.sort_by(|left, right| {
                    right.0.partial_cmp(&left.0).unwrap_or(std::cmp::Ordering::Equal)
                });
                let mut left = remaining - allocated;
                let mut index = 0usize;
                while left > 0 {
                    frames[fractional[index % count].1] += 1;
                    left -= 1;
                    index += 1;
                }
            } else {
                for index in 0..count {
                    frames[index] += remaining / count + usize::from(index < remaining % count);
                }
            }
        }
        for (index, phone) in slice.iter_mut().enumerate() {
            phone.frames = frames[index];
            phone.duration_seconds = frames[index] as f64 * step;
        }
        cursor = end;
    }
    result.natural_frames = result.durations.iter().map(|phone| phone.frames).collect();
    Ok(())
}
