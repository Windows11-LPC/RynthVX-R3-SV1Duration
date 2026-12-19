mod seating;
mod augmentation;
mod seeds;
mod timeline;
pub(crate) mod spatial;
pub(crate) use augmentation::prepare_members;

#[cfg(feature = "acoustic-diagnostic")]
pub fn diagnostic_members(voice: &super::voice::PreparedVoice, phrase: &super::score::PreparedPhrase, seating: &SeatingPlan) -> super::voice::Result<Vec<super::score::PreparedPhrase>> {
    prepare_members(voice, phrase, seating)
}

use crate::model::RetakeSeeds;
use super::{plan::VoiceInput, score::PreparedPhrase, voice::{Result, Speaker, VoiceError}};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq)]
pub struct UnisonSettings {
    pub count: usize,
    pub part: String,
    pub seed: u32,
    pub full_size: usize,
    pub center: i32,
    pub spacing: f32,
}

impl Default for UnisonSettings {
    fn default() -> Self {
        Self {count:1,part:String::new(),seed:0,full_size:0,center:0,spacing:0.7}
    }
}

#[derive(Clone, Debug)]
pub struct SeatingPlan {
    pub part: String,

    pub rows: Vec<Vec<usize>>,
    pub speakers: Vec<Option<usize>>,
    pub first: usize,
    pub count: usize,
}

impl UnisonSettings {
    pub fn requires_members(&self) -> bool {
        self.count > 1 || self.full_size > 1
    }

    pub fn from_input(input: &VoiceInput) -> Result<Self> {

        Self::from_voice(input.instance_options.get("voice"))
    }

    pub fn from_voice(value: Option<&Value>) -> Result<Self> {
        let mut settings=Self::default();
        let Some(value)=value else{return Ok(settings)};
        let object=value.as_object().ok_or_else(||VoiceError::new("voice must be an object"))?;
        for (key,value) in object {
            match key.as_str() {

                "choirNumStems" => settings.count=integer(value,key)?.clamp(1,16) as usize,
                "choirPartName" => settings.part=value.as_str().ok_or_else(||invalid(key))?.into(),
                "choirSeatingSeed" => settings.seed=integer(value,key)? as u32,
                "choirSeatingFullSize" => settings.full_size=usize::try_from(integer(value,key)?).map_err(|_|invalid(key))?,
                "choirSeatingCenterIndex" => settings.center=i32::try_from(integer(value,key)?).map_err(|_|invalid(key))?,
                "choirSeatingSeparation" => settings.spacing=value.as_f64().filter(|n|n.is_finite())
                    .map(|n|n as f32).filter(|n|n.is_finite()).ok_or_else(||invalid(key))?,
                _=>(),
            }
        }
        if settings.full_size>4096 {return Err(VoiceError::new("Unison seating count exceeds the supported range"))}
        Ok(settings)
    }

    pub fn seating(&self, speakers: &[Speaker]) -> Result<SeatingPlan> {
        seating::prepare(self,speakers)
    }

    pub fn member_phrase(&self, phrase: &PreparedPhrase, index: usize) -> Result<PreparedPhrase> {
        self.member_phrase_at(phrase, index, index)
    }

    /// Clones `phrase` for local stem `index`, offsetting retake seeds by the
    /// global ensemble seat `global_member` so split unison tracks diverge.
    pub fn member_phrase_at(
        &self,
        phrase: &PreparedPhrase,
        index: usize,
        global_member: usize,
    ) -> Result<PreparedPhrase> {
        if index>=self.count {return Err(VoiceError::new("Unison member index is out of range"))}
        let mut member=phrase.clone();
        let offset=(global_member as u32).wrapping_mul(7919);
        if offset!=0 {
            for (source,seeds) in member.source_note_ids.iter().zip(&mut member.retake_seeds) {
                if source.is_some() {
                    let old=seeds.unwrap_or_default();
                    *seeds=Some(RetakeSeeds {duration:old.duration.wrapping_add(offset),
                        pitch:old.pitch.wrapping_add(offset),timbre:old.timbre.wrapping_add(offset)});
                }
            }
        }
        Ok(member)
    }
}

fn integer(value: &Value,key: &str)->Result<i64> {value.as_i64().ok_or_else(||invalid(key))}
fn invalid(key:&str)->VoiceError {VoiceError::new(format!("Invalid unison parameter {key}"))}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cropped_split_unison_preserves_seating_offset_and_seed() {
        let speakers: Vec<_> = (0..4)
            .map(|id| Speaker {
                id,
                name: format!("singer-{id}"),
                part: "S".into(),
                gain_db: 0.0,
            })
            .collect();
        let a = UnisonSettings::from_voice(Some(&serde_json::json!({
            "choirNumStems": 1,
            "choirSeatingFullSize": 4,
            "choirSeatingCenterIndex": 2,
            "choirSeatingSeed": 42
        })))
        .unwrap();
        let b = UnisonSettings::from_voice(Some(&serde_json::json!({
            "choirNumStems": 1,
            "choirSeatingFullSize": 4,
            "choirSeatingCenterIndex": 3,
            "choirSeatingSeed": 42
        })))
        .unwrap();
        let plan_a = a.seating(&speakers).unwrap();
        let plan_b = b.seating(&speakers).unwrap();
        assert_ne!(plan_a.first, plan_b.first);
        assert_eq!(plan_a.speakers.len(), 4);
        assert_eq!(plan_a.count, 1);

        // Verify global seat offset multiplies retake seeds uniquely per split track.
        let mut phrase = PreparedPhrase {
            sv1_controls: None,
            sv1_features: Default::default(),
            provider_source: Vec::new(),
            experimental_dds_expression: false,
            experimental_style_range: None,
            unison_notes: Vec::new(),
            unison: a.clone(),
            note_errors: Default::default(),
            phone_labels: Default::default(),
            vocoder_phone_labels: Default::default(),
            automation: None,
            voice_parameters: Default::default(),
            vocal_modes: None,
            mode_coefficients: None,
            pitch_controls: None,
            performance_controls: None,
            records: Vec::new(),
            notes: Vec::new(),
            f0_short_rests: Vec::new(),
            f0_post_rest_splits: Vec::new(),
            source_note_ids: vec![Some(1)],
            phone_sources: Vec::new(),
            dictionary_fallbacks: Default::default(),
            dictionary_marks: Default::default(),
            dictionary_timing_changes: Default::default(),
            dictionary_pitch_changes: Default::default(),
            phoneme_controls: Default::default(),
            retake_seeds: vec![Some(RetakeSeeds { duration: 10, pitch: 20, timbre: 30 })],
            choir_timbre_seeds: None,
            start_seconds: 0.0,
            visible_begin_seconds: 0.0,
            visible_end_seconds: None,
        };
        phrase.unison = b.clone();
        let first_seat = a.member_phrase_at(&phrase, 0, plan_a.first).unwrap();
        let second_seat = b.member_phrase_at(&phrase, 0, plan_b.first).unwrap();
        assert_ne!(first_seat.retake_seeds, second_seat.retake_seeds);
    }
}
