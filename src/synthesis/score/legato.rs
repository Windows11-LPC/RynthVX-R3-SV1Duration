//! Notes are held across rests shorter than 250 ms before phoneme allocation,
//! while keeping rests longer than 100 ms visible to the pitch predictor.

use std::ops::Range;



#[derive(Clone, Debug)]
pub(crate) struct FoldedRest {
    pub note_range: Range<usize>,
    pub duration_seconds: f64,
}
