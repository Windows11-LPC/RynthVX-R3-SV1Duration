use super::super::{Result, score::Note};

fn fnv(bytes: &[u8], mut state: u64) -> u64 {
    for &byte in bytes {
        state = (state ^ u64::from(byte)).wrapping_mul(0x100000001b3);
    }
    state
}
fn combine(a: u64, b: u64) -> u64 {
    a ^ b
        .wrapping_add(a << 6)
        .wrapping_add(a >> 2)
        .wrapping_add(0x9e3779b9)
}
pub(super) fn offsets(notes: &[Note], member: u32) -> Result<Vec<f64>> {
    let raw = notes
        .iter()
        .map(|note| {
            if note.duration_ticks == 0 {
                return Err("Instrument ensemble requires original note duration".into());
            }
            let pitch = note.pitch as f32;
            let pitch = if pitch == 0. { 0. } else { pitch };
            let a = fnv(&note.duration_ticks.to_le_bytes(), 0xcbf29ce484222325);
            let b = fnv(&pitch.to_le_bytes(), 0xcbf29ce484222325);
            let seed = note.pitch_seed.wrapping_add(member.wrapping_mul(7919));
            let h = combine(combine(a, b), fnv(&seed.to_le_bytes(), 0xcbf29ce484222325));
            let draw = (h.wrapping_mul(0x5deece66d).wrapping_add(11) >> 16) as u32;
            Ok(((draw as f32 * 2f32.powi(-32)).min(0.999_999_9) - 0.5) as f64)
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(notes
        .iter()
        .enumerate()
        .map(|(i, n)| {
            let mut total = 0f64;
            for delta in -2isize..=2 {
                total += raw[(i as isize + delta).clamp(0, raw.len() as isize - 1) as usize];
            }
            (total * f64::from(n.pitch_dispersion)) / 5.
        })
        .collect())
}
