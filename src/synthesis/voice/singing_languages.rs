use super::{VoiceConfiguration, VoiceFamily};
use crate::model::Language;

impl VoiceConfiguration {
    /// Language ids the voice sings: those it declares, plus Vietnamese on
    /// second-generation voices that declare Vietnamese's host language.
    pub fn singing_languages(&self) -> Vec<String> {
        let mut languages = self.supported_languages.clone();
        let host = Language::Vietnamese.model_language();
        if self.family == VoiceFamily::Sv2
            && languages.iter().any(|id| Language::parse(id) == Some(host))
            && !languages
                .iter()
                .any(|id| Language::parse(id) == Some(Language::Vietnamese))
        {
            languages.push(Language::Vietnamese.id().to_owned());
        }
        languages
    }
}
