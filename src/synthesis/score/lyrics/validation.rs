use super::LyricFrontend;
use crate::{
    model::Language,
    synthesis::voice::{PreparedTree, Result, VoiceError},
};

impl LyricFrontend {
    /// Validate using the same alphabet conversion and model as synthesis.
    pub fn validate_phonemes(
        &self,
        language: Language,
        text: &str,
        xsampa: bool,
        tree: &PreparedTree,
    ) -> Result<()> {
        if !self.dictionaries.contains_key(&language) {
            return Err(VoiceError::new(format!(
                "The current voice does not support {}",
                language.label()
            )));
        }
        let tokens = text
            .split_whitespace()
            .map(|token| self.input_token(language, token, self.xsampa(xsampa), tree))
            .collect::<Result<Vec<_>>>()?;
        for token in self.convert_tokens(language, &tokens)? {
            let resolved = self.resolve_token(language, &token, tree)?;
            if resolved.used_silence_fallback {
                return Err(VoiceError::new(format!(
                    "{} does not support phoneme: {token}",
                    language.label()
                )));
            }
        }
        Ok(())
    }
}
