use super::Contract;
use crate::synthesis::{
    stages::timbre::TimbreRequest,
    voice::{Result, VoiceError},
};

pub(super) struct Records {
    pub log_hz: Vec<f32>,
    pub local_parameters: Vec<i32>,
    pub shape: Vec<f32>,
    pub noise_scale: Vec<f32>,
    pub offset: Vec<f32>,
}

pub(super) fn prepare(
    input: &TimbreRequest<'_>,
    contract: Contract,
    log_hz: Vec<f32>,
) -> Result<Records> {
    if input.notes.len() != input.note_modulation.len()
        || input.phone_impulses.is_some()
        || input.frame_controls.is_some()
    {
        return Err(VoiceError::new(
            "Compatible acoustics requires unmodified frame conditions",
        ));
    }
    let mut note_frames = vec![0_usize; input.notes.len()];
    let mut last_note = 0;
    let mut total = 0_usize;
    let mut local_parameters = Vec::with_capacity(input.phones.len());
    let mut shape = Vec::new();
    let mut noise_scale = Vec::new();
    let mut offset = Vec::new();
    if input.sv1_controls.is_some_and(|controls| controls.phone_alternatives.len() != input.phones.len()
        || controls.timbre_expression.len() != input.notes.len())
    {
        return Err(VoiceError::new("SV1 acoustic controls differ from the note/phoneme timeline"));
    }
    for (phone_index, phone) in input.phones.iter().enumerate() {
        if phone.note_index >= note_frames.len() || phone.note_index < last_note {
            return Err(VoiceError::new(
                "Compatible acoustic phones are outside their note timeline",
            ));
        }
        last_note = phone.note_index;
        total = total
            .checked_add(phone.frames)
            .filter(|&count| count <= i32::MAX as usize)
            .ok_or_else(|| {
                VoiceError::new("Compatible acoustic timeline exceeds signed frame range")
            })?;
        note_frames[phone.note_index] += phone.frames;
        let note = &input.note_modulation[phone.note_index];
        if note
            .factor
            .is_some_and(|value| !value.is_nan() && value != 1.0)
        {
            return Err(VoiceError::new(
                "Compatible acoustic note factors do not use the version-2 control path",
            ));
        }
        let (seed, controls) = match contract {
            Contract::Compatible => {

                (note.timbre_seed.unwrap_or(0) as i32, [1.0, 1.0, 0.0])
            }
            Contract::Native => {
                let mut seed = note.timbre_seed.unwrap_or(0);
                let expression = input.sv1_controls.map_or(0.0, |controls| controls.timbre_expression[phone.note_index]);
                let alternative = input.sv1_controls.map_or(0, |controls| controls.phone_alternatives[phone_index]);
                // Alternatives perturb the per-phone acoustic seed without changing its symbol.
                if alternative > 0 && !phone.token.is_empty() {
                    seed ^= alternative.wrapping_add(0x2b5a5);
                }
                let controls = native_controls(seed, expression);

                (seed as i32, controls)
            }
        };
        local_parameters.push(seed);
        shape.extend(std::iter::repeat_n(controls[0], phone.frames));
        noise_scale.extend(std::iter::repeat_n(controls[1], phone.frames));
        offset.extend(std::iter::repeat_n(controls[2], phone.frames));
    }
    if total != log_hz.len()
        || input.requested_frame > total
        || total == 0
        || note_frames
            .iter()
            .zip(input.note_modulation)
            .any(|(&frames, note)| frames != note.frames)
    {
        return Err(VoiceError::new(
            "Compatible acoustic note, phone and pitch timelines differ",
        ));
    }
    Ok(Records {
        log_hz,
        local_parameters,
        shape,
        noise_scale,
        offset,
    })
}

// The legacy take stores expression relative to the neutral factor of one;
// the default seed has a different sampler prior.
fn native_controls(seed: u32, expression: f32) -> [f32; 3] {
    let factor = 1.0 + expression;
    if seed == 0 {
        let shape = if factor < 0.5 { factor + factor } else { 0.995 };
        [shape.max(0.5), (factor * 0.5).clamp(0.0, 1.0), 1.0 - (factor - 1.0).max(0.0)]
    } else {
        [0.995, factor.clamp(0.0, 1.0), (0.2_f64 - f64::from(factor - 1.0) * 0.2) as f32]
    }
}

#[cfg(test)]
mod tests {
    use super::native_controls;

    fn assert_close(actual: [f32; 3], expected: [f32; 3]) {
        for (a, e) in actual.into_iter().zip(expected) {
            assert!((a - e).abs() < 1e-6, "expected {expected:?}, got {actual:?}");
        }
    }

    #[test]
    fn native_controls_clamp_source_temp_and_preserve_guidance() {
        assert_close(native_controls(0, 0.0), [0.995, 0.5, 1.0]);
        assert_close(native_controls(0, 0.5), [0.995, 0.75, 0.5]);
        assert_close(native_controls(0, -0.8), [0.5, 0.1, 1.0]);
        assert_close(native_controls(0, -1.5), [0.5, 0.0, 1.0]);

        assert_close(native_controls(42, 0.0), [0.995, 1.0, 0.2]);
        assert_close(native_controls(42, -0.4), [0.995, 0.6, 0.28]);
        assert_close(native_controls(42, -1.5), [0.995, 0.0, 0.5]);
        assert_close(native_controls(42, 0.5), [0.995, 1.0, 0.1]);
    }
}
