use super::Source;
use crate::synthesis::instruments::performance::Performance;

pub(super) fn mix(
    sources: &[Source],
    performance: &[Performance],
    layout: &[Vec<(usize, usize)>],
    spatial: bool,
    cursor: i64,
    frames: usize,
) -> Vec<Vec<[f32; 4]>> {
    let mut block = vec![vec![[0.0; 4]; frames]; layout.len().max(1)];
    for (lane, samples) in block.iter_mut().enumerate() {
        if spatial {
            for &(source, member) in &layout[lane] {
                sources[source].add(cursor, samples, &performance[source], Some(member));
            }
        } else {
            for (source, controls) in sources.iter().zip(performance) {
                source.add(cursor, samples, controls, None);
            }
        }
    }
    block
}
