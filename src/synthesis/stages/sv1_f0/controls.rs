use super::Contract;

use crate::synthesis::{
    inference::noise::seeds::SeedSource,
    stages::{
        f0::{TimedPhone, expression::expression_controls, frontend::FrontendNote},
        sv1_noise::Normal,
    },
    voice::{Result, VoiceError},
};

pub(super) struct Controls {
    pub positions: Vec<[f32; 3]>,
    pub noise: Vec<f32>,
}

#[derive(Clone, Copy)]
pub(super) struct Defaults {
    pub temperature: f32,
    pub flagged_temperature_scale: f32,
    pub position_scale: f32,
    pub expressiveness_offset: f32,
    pub expressiveness_scale: f32,
    pub position_a: f32,
}

#[allow(dead_code)]
#[expect(clippy::too_many_arguments, reason = "Native synthesis contract keeps independent signal inputs, output buffers and cancellation explicit")]
pub(super) fn prepare(
    notes: &[FrontendNote],
    note_frames: &[usize],
    phones: &[TimedPhone],
    phone_frames: &[usize],
    total_frames: usize,
    defaults: Defaults,
    contract: Contract,
    pitch_seeds: &[u32],
    expression: Option<&[f32]>,
) -> Result<Controls> {
    prepare_with_rap_flags(
        notes,
        note_frames,
        phones,
        phone_frames,
        total_frames,
        defaults,
        contract,
        pitch_seeds,
        expression,
        None,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn prepare_with_rap_flags(
    notes: &[FrontendNote],
    note_frames: &[usize],
    phones: &[TimedPhone],
    phone_frames: &[usize],
    total_frames: usize,
    defaults: Defaults,
    contract: Contract,
    pitch_seeds: &[u32],
    expression: Option<&[f32]>,
    enhancements: Option<&[f32]>,
    rap_active: Option<&[bool]>,
) -> Result<Controls> {
    if notes.len() != note_frames.len()
        || notes.len() != pitch_seeds.len()
        || phones.len() != phone_frames.len()
        || !defaults.temperature.is_finite()
        || !defaults.flagged_temperature_scale.is_finite()
        || !defaults.position_scale.is_finite()
        || !defaults.expressiveness_offset.is_finite()
        || !defaults.expressiveness_scale.is_finite()
        || !defaults.position_a.is_finite()
        || notes.iter().any(|note| note.kind > 2)
        || rap_active.is_some_and(|flags| flags.len() != notes.len())
        || expression.is_some_and(|values| values.len() != notes.len()
            || values.iter().any(|value| !value.is_finite() || !(-2.0..=2.0).contains(value)))
        || enhancements.is_some_and(|values| values.len() != notes.len()
            || values.iter().any(|value| !value.is_finite() || !(0.0..=1.0).contains(value)))
    {
        return Err(VoiceError::new("Invalid version 1 F0 default controls"));
    }
    let note_total = note_frames
        .iter()
        .try_fold(0_usize, |sum, &count| sum.checked_add(count))
        .filter(|&total| total <= total_frames && total_frames <= i32::MAX as usize)
        .ok_or_else(|| VoiceError::new("Version 1 F0 frame count overflow"))?;
    let mut temperature = Vec::with_capacity(total_frames);
    let mut position_a = vec![defaults.position_a; total_frames];
    let mut position_c = Vec::with_capacity(total_frames);
    for (index, (note, &count)) in notes.iter().zip(note_frames).enumerate() {
        let (note_temperature, value) = match contract {
            Contract::Compatible => {
                let controls = expression_controls(
                    note.kind,
                    note.performance.expression_x,
                    note.performance.expression_y,
                );
                let mut temperature = if note.flag {
                    f64::from(defaults.temperature) * f64::from(defaults.flagged_temperature_scale)
                } else {
                    f64::from(defaults.temperature)
                };
                if let Some(controls) = controls {
                    temperature *= f64::from(controls.expression + controls.expression);
                }
                (
                    temperature as f32,
                    controls.map_or(0.0, |controls| controls.position_c),
                )
            }
            Contract::Native { enhancement } => {
                let mut note_temp = f64::from(defaults.temperature);
                if rap_active.is_some_and(|flags| flags[index]) {
                    note_temp *= f64::from(defaults.flagged_temperature_scale);
                }
                let expr = f64::from(expression.map_or(0.0, |values| values[index]));
                let shifted = expr + 1.0;
                let factor = if shifted >= 1.0 {
                    shifted - 0.5
                } else {
                    shifted * 0.5
                }
                .clamp(0.0, 1.5);
                note_temp *= factor * 2.0;
                let note_enhancement = if note.kind == 1 {
                    0.0
                } else {
                    enhancements.map_or(enhancement, |values| values[index].clamp(0.0, 1.0))
                };
                (
                    note_temp as f32,
                    note_enhancement,
                )
            }
        };
        temperature.extend(std::iter::repeat_n(note_temperature, count));
        position_c.extend(std::iter::repeat_n(value, count));
    }
    if total_frames > note_total {
        temperature.resize(
            total_frames,
            temperature.last().copied().unwrap_or(defaults.temperature),
        );
        position_c.resize(total_frames, position_c.last().copied().unwrap_or(0.0));
    }
    smooth(&mut temperature);
    smooth(&mut position_a);
    smooth(&mut position_c);
    let positions = temperature
        .iter()
        .zip(position_a)
        .zip(position_c)
        .map(|((&temperature, a), c)| {
            let position_b = match contract {
                Contract::Compatible => {

                    let scale = if f64::from(temperature) > 0.8 {
                        ((1.2 - f64::from(temperature)) / 0.4).max(0.0)
                    } else {
                        1.0
                    };
                    (f64::from(defaults.position_scale) * scale) as f32
                }
                Contract::Native { .. } => {

                    if temperature > 0.8 {
                        defaults.position_scale * (temperature * -2.5 + 3.0).max(0.0)
                    } else {
                        defaults.position_scale
                    }
                }
            };
            [a, position_b, c]
        })
        .collect();
    let tokens: Vec<&str> = phones.iter().map(|phone|
        crate::synthesis::voice::resource_phone_symbol(&phone.token).unwrap_or(&phone.token)).collect();
    let mut phone_seeds = SeedSource::context(&tokens, phone_frames, "magic", 0)
        .map_err(|error| VoiceError::new(error.to_string()))?;
    let mut note_seeds = SeedSource::new(pitch_seeds, note_frames)
        .map_err(|error| VoiceError::new(error.to_string()))?;
    let mut normal = Normal::new(123);
    let mut last_phone = 0;
    let mut last_note = 0;
    let noise = temperature
        .into_iter()
        .map(|temperature| {
            let phone = phone_seeds.next_event();
            let note = note_seeds.next_event();
            if let Some(seed) = phone {
                last_phone = seed;
            }
            if let Some(seed) = note {
                last_note = seed;
            }
            if phone.is_some() || note.is_some() {
                normal.reseed(last_phone ^ last_note);
            }
            let amplitude = if temperature < 0.5 {
                temperature * 2.0
            } else {
                1.0
            };
            normal.next() * amplitude
        })
        .collect();
    Ok(Controls { positions, noise })
}

#[allow(dead_code)]
pub(super) fn vibrato(
    notes: &[FrontendNote],
    note_frames: &[usize],
    total_frames: usize,
    values: Option<&[f32]>,
) -> Result<Vec<f32>> {
    vibrato_with_expressiveness(notes, note_frames, total_frames, values, 0.0, 1.0)
}

pub(super) fn vibrato_with_expressiveness(
    notes: &[FrontendNote],
    note_frames: &[usize],
    total_frames: usize,
    values: Option<&[f32]>,
    expressiveness_offset: f32,
    expressiveness_scale: f32,
) -> Result<Vec<f32>> {
    if !expressiveness_offset.is_finite() || !expressiveness_scale.is_finite() {
        return Err(VoiceError::new("DDS vibrato expressiveness config must be finite"));
    }
    let total: usize = note_frames.iter().sum();
    if total_frames < total {
        return Err(VoiceError::new("DDS vibrato target frames are smaller than its notes"));
    }
    let raw = match values {
        Some(values) if values.len() == total_frames => values.to_vec(),
        Some(values) if values.len() == total => values.to_vec(),
        Some(_) => {
            return Err(VoiceError::new(
                "DDS vibrato controls differ from its note frame count",
            ));
        }
        None => notes
            .iter()
            .zip(note_frames)
            .flat_map(|(note, &count)| std::iter::repeat_n(note.performance.vibrato as f32, count))
            .collect(),
    };
    if raw.iter().any(|value| !value.is_finite()) {
        return Err(VoiceError::new("DDS vibrato controls must be finite"));
    }
    Ok((0..total_frames)
        .map(|frame| {
            raw.get(frame)
                .map_or(expressiveness_offset, |&value| {
                    (value.clamp(0.0, 2.0) - 1.0) * expressiveness_scale + expressiveness_offset
                })
        })
        .collect())
}

fn smooth(values: &mut [f32]) {
    let previous_weight = 1.0_f32 - 0.95;
    for index in 1..values.len() {
        values[index] = previous_weight * values[index - 1] + 0.95 * values[index];
    }
    for index in (0..values.len().saturating_sub(1)).rev() {
        values[index] = previous_weight * values[index + 1] + 0.95 * values[index];
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{NoteMode, NotePerformance};

    fn base_note() -> FrontendNote {
        FrontendNote {
            leading_gap_seconds: 0.0,
            gap_prefix: Vec::new(),
            gap_suffix: 0,
            phones: vec!["a".into()],
            pitch: 60.0,
            pitch_offset: 0.0,
            duration_seconds: 0.25,
            frame_seconds: 0.005,
            kind: 0,
            flag: false,
            even_syllable_duration: false,
            sv2_parts: false,
            tag: None,
            parts: 1,
            part_index: 0,
            appended_durations: Vec::new(),
            performance: NotePerformance::default(),
        }
    }

    #[test]
    fn controls_and_vibrato_extend_when_phone_clock_exceeds_notes() {
        let note = base_note();
        let notes = [note.clone(), note];
        let note_frames = [50, 50];
        let phones = [
            TimedPhone {
                xsampa: false,
                note_index: 0,
                language: "japanese".into(),
                token: "a".into(),
                frames: 51,
            },
            TimedPhone {
                xsampa: false,
                note_index: 1,
                language: "japanese".into(),
                token: "a".into(),
                frames: 51,
            },
        ];
        let phone_frames = [51, 51];
        let total_frames = 102;
        let defaults = Defaults {
            temperature: 0.8,
            flagged_temperature_scale: 0.7,
            position_scale: 1.0,
            expressiveness_offset: 0.0,
            expressiveness_scale: 1.0,
            position_a: f32::from_bits(0x3f7e_b852),
        };
        let controls = prepare(
            &notes,
            &note_frames,
            &phones,
            &phone_frames,
            total_frames,
            defaults,
            Contract::Native { enhancement: 1.0 },
            &[1, 2],
            None,
        )
        .unwrap();
        assert_eq!(controls.positions.len(), total_frames);
        assert_eq!(controls.noise.len(), total_frames);

        let expr = vibrato(&notes, &note_frames, total_frames, None).unwrap();
        assert_eq!(expr.len(), total_frames);
        let note_only = vec![1.0_f32; 100];
        let padded_expr = vibrato(&notes, &note_frames, total_frames, Some(&note_only)).unwrap();
        assert_eq!(padded_expr.len(), total_frames);
    }

    #[test]
    fn native_controls_apply_position_a_rap_scale_piecewise_expression_and_vibrato_config() {
        let mut rap_note = base_note();
        rap_note.performance.mode = NoteMode::Rap;
        let notes = [base_note(), rap_note];
        let note_frames = [4, 4];
        let phones = [
            TimedPhone {
                xsampa: false,
                note_index: 0,
                language: "mandarin".into(),
                token: "a".into(),
                frames: 4,
            },
            TimedPhone {
                xsampa: false,
                note_index: 1,
                language: "mandarin".into(),
                token: "a".into(),
                frames: 4,
            },
        ];
        let defaults = Defaults {
            temperature: 0.8,
            flagged_temperature_scale: 0.5,
            position_scale: 1.0,
            expressiveness_offset: -0.2,
            expressiveness_scale: 1.5,
            position_a: 0.91,
        };
        let controls = prepare_with_rap_flags(
            &notes,
            &note_frames,
            &phones,
            &[4, 4],
            8,
            defaults,
            Contract::Native { enhancement: 0.6 },
            &[1, 2],
            Some(&[0.5, 0.0]),
            None,
            Some(&[false, true]),
        )
        .unwrap();
        assert!(controls.positions.iter().all(|p| (p[0] - 0.91).abs() < 1e-6));
        assert!(controls.positions.iter().all(|p| (p[2] - 0.6).abs() < 1e-6));
        // Note 0 has expr +0.5 -> piecewise factor 1.0 * 2.0 = 2.0 => temp 1.6 (> 0.8 -> position_b reduced).
        // Note 1 has rap_active=true & expr 0.0 => temp 0.8 * 0.5 = 0.4 (<= 0.8 -> position_b == 1.0).
        assert!(controls.positions[0][1] < controls.positions[7][1]);

        let mut rest_note = base_note();
        rest_note.kind = 1;
        let enh_notes = [base_note(), rest_note];
        let enhanced = prepare_with_rap_flags(
            &enh_notes,
            &note_frames,
            &phones,
            &[4, 4],
            8,
            defaults,
            Contract::Native { enhancement: 1.0 },
            &[1, 2],
            Some(&[-1.5, 1.5]),
            Some(&[0.25, 0.9]),
            None,
        )
        .unwrap();
        // Forward+backward `smooth` pulls frame 3 toward rest frame 4 (0.0); frame 0 stays ~0.25, rest tail decays to 0.0.
        assert!((enhanced.positions[0][2] - 0.25).abs() < 1e-3);
        assert!(enhanced.positions[0][2] > enhanced.positions[3][2]);
        assert!(enhanced.positions[3][2] > enhanced.positions[4][2]);
        assert!(enhanced.positions[7][2] < 0.02);
        assert_eq!(enhanced.positions[0][1], 1.0);

        let vib = vibrato_with_expressiveness(
            &notes,
            &[2, 2],
            6,
            Some(&[0.5_f32, 1.0, 1.5, 2.0]),
            -0.2,
            1.5,
        )
        .unwrap();
        assert_eq!(vib.len(), 6);
        assert!((vib[0] - (-0.95)).abs() < 1e-5);
        assert!((vib[1] - (-0.2)).abs() < 1e-5);
        assert!((vib[2] - 0.55).abs() < 1e-5);
        assert!((vib[3] - 1.3).abs() < 1e-5);
        assert!((vib[4] - (-0.2)).abs() < 1e-5);
        assert!((vib[5] - (-0.2)).abs() < 1e-5);
    }
}
