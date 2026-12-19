use super::{SeatingPlan, UnisonSettings};

pub(crate) fn member_gains(settings: &UnisonSettings, seating: &SeatingPlan) -> Vec<[f32; 2]> {
    if seating.speakers.len() == 1 {
        return vec![[1.0; 2]];
    }
    let mut gains = vec![[0.0; 2]; seating.speakers.len()];
    for (row, seats) in seating.rows.iter().enumerate() {
        let depth = 1.0 + (row as f32 - (seating.rows.len() - 1) as f32 * 0.5) * 0.5;
        for (column, &index) in seats.iter().enumerate() {
            let x = (column as f32 - (seats.len() - 1) as f32 * 0.5) * settings.spacing;
            let pan = x / x.hypot(depth);
            let angle = (pan + 1.0) * std::f32::consts::FRAC_PI_4;
            gains[index] = [angle.cos(), angle.sin()];
        }
    }
    gains[seating.first..seating.first + seating.count].to_vec()
}
