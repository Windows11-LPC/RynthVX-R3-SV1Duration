/// Derives an explicit acoustic seed for every Choir row, including unseeded rests.
pub(super) fn choir_timbre_seed(original: Option<u32>, seat: usize) -> u32 {
    let increment = 2 * u64::from(original.unwrap_or(0)) + 1;
    let state = increment
        .wrapping_mul(0x5851_f42d_4c95_7f2e)
        .wrapping_add(0x12d3_d7b1_ed8e_e314)
        .wrapping_add((seat as u64).wrapping_mul(0x018f_ade9_0000_0000));
    (((state >> 45) ^ (state >> 27)) as u32).rotate_right((state >> 59) as u32)
}
