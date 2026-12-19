use super::FeatureNetwork;
use crate::{
    model::Language,
    synthesis::{
        inference::ops::embedding::Embedding,
        stages::f0::TimedPhone,
        voice::{PhoneticMap, Result, VoiceError},
    },
};

pub(super) enum PhoneEncoder {
    Categorical(Embedding),
    Phonetic(PhoneticMap),
}
pub(super) enum PhoneValues {
    Categorical(Vec<usize>),
    Phonetic(Vec<f32>),
}
pub struct FeaturePhones {
    pub language_ids: Vec<usize>,
    pub vowels: Vec<bool>,
    pub(crate) split_nuclei: Vec<bool>,
    pub(super) values: PhoneValues,
}

impl FeaturePhones {
    pub fn pitch_noise_tokens(&self, phones: &[TimedPhone]) -> Result<Vec<String>> {
        if self.language_ids.len() != phones.len() {
            return Err(VoiceError::new("F0 phone identities differ from the timeline"));
        }
        // Pitch hashes model spellings even when its embeddings use numeric
        // IDs. Converted banks must hash the converted alphabet, not UI labels.
        Ok(phones.iter().map(|phone| {
            crate::synthesis::voice::model_phone_symbol(&phone.token)
                .unwrap_or(&phone.token)
                .to_owned()
        }).collect())
    }

    pub fn noise_tokens(&self,phones:&[TimedPhone])->Result<Vec<String>> {
        match &self.values {
            // Use model phone IDs for categorical noise seeds.
            PhoneValues::Categorical(ids) if ids.len()==phones.len()=>Ok(ids.iter().map(usize::to_string).collect()),
            PhoneValues::Categorical(_)=>Err(VoiceError::new("F0 phone identities differ from the timeline")),
            // Descriptor inputs retain their model tokens.
            PhoneValues::Phonetic(_)=>Ok(phones.iter().map(|phone|
                crate::synthesis::voice::resource_phone_symbol(&phone.token).unwrap_or(&phone.token).to_owned()).collect()),
        }
    }
}

impl FeatureNetwork<'_> {
    pub fn prepare_phones(&self, phones: &[TimedPhone]) -> Result<FeaturePhones> {
        let mut language_ids = Vec::with_capacity(phones.len());
        let mut vowels = Vec::with_capacity(phones.len());
        let mut split_nuclei = Vec::with_capacity(phones.len());
        let values = match &self.phone_encoder {
            PhoneEncoder::Categorical(_) => {
                let mut ids = Vec::with_capacity(phones.len());
                for phone in phones {
                    let resolved = self.tree.resolve_phone_alphabet(&phone.language, &phone.token,phone.xsampa)?;
                    vowels.push(matches!(resolved.source_class,Some("vowel"|"diphthong")));
                    split_nuclei.push(matches!(resolved.source_class,Some("vowel"|"diphthong"|"coda")));
                    ids.push(resolved.unified_phone_index);
                    language_ids.push(resolved.language_index);
                }
                PhoneValues::Categorical(ids)
            }
            PhoneEncoder::Phonetic(map) => {
                let mut values = Vec::with_capacity(phones.len() * 73);
                for phone in phones {
                    let language = Language::parse(&phone.language).ok_or_else(|| {
                        VoiceError::new(format!("Unknown phonetic language {}", phone.language))
                    })?;
                    let language_id = map
                        .languages
                        .iter()
                        .position(|name| name == language.id())
                        .ok_or_else(|| {
                            VoiceError::new("Phonetic language absent from original map")
                        })?;
                    // An X-SAMPA phone has descriptors under the language
                    // phone it stands for; it keeps its own conditioning.
                    let (descriptor_language, token) = if phone.xsampa {
                        self.tree.xsampa_source(language.id(), &phone.token)?
                    } else {
                        (language.id(), phone.token.as_str())
                    };
                    let row = map.encode(descriptor_language, token)?;

                    let is_vowel = row[24] == 1.0 || row[25] == 1.0;
                    vowels.push(is_vowel);
                    let raw = crate::synthesis::voice::model_phone_symbol(token).unwrap_or(token);
                    let is_coda = matches!(raw, "-i" | "-u" | "-N" | "-ii" | "-uu" | "-NN");
                    split_nuclei.push(is_vowel || is_coda);
                    values.extend(row);
                    language_ids.push(language_id);
                }
                PhoneValues::Phonetic(values)
            }
        };
        Ok(FeaturePhones {
            language_ids,
            vowels,
            split_nuclei,
            values,
        })
    }
    pub(super) fn phonetic(&self) -> bool {
        matches!(self.phone_encoder, PhoneEncoder::Phonetic(_))
    }
}
