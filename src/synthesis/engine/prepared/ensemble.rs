use super::OwnerSynthesis;
use crate::synthesis::engine::PcmComponents;

/// The lead acoustics live in the enclosing owner. Keep its unmixed PCM and
/// every other member so edits never use the mixed waveform as a member baseline.
#[derive(Debug)]
pub(crate) struct EnsembleSynthesis {
    pub speakers: Vec<Option<usize>>,
    pub first_components: PcmComponents,
    pub remaining: Vec<OwnerSynthesis>,
}

impl EnsembleSynthesis {
    pub(crate) fn member<'a>(
        &'a self,
        owner: &'a OwnerSynthesis,
        index: usize,
    ) -> Option<(&'a OwnerSynthesis, &'a PcmComponents)> {
        if index == 0 {
            return Some((owner, &self.first_components));
        }
        self.remaining
            .get(index - 1)
            .map(|state| (state, &state.components))
    }

    pub(super) fn memory_bytes(&self) -> usize {
        std::mem::size_of_val(self)
            .saturating_add(self.speakers.capacity() * std::mem::size_of::<Option<usize>>())
            .saturating_add(self.first_components.memory_bytes())
            .saturating_add(
                self.remaining
                    .iter()
                    .map(OwnerSynthesis::memory_bytes)
                    .sum::<usize>(),
            )
    }
}
