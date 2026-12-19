use std::collections::BTreeMap;
use crate::synthesis::{plan::{OwnerInput,GlobalBlick},voice::{Result,VoiceError}};
use super::{PreparedPhrase,PhoneSource};
mod strength;
mod timing;
pub use strength::{StrengthEnvelope,activity};
pub use timing::apply;

#[derive(Clone,Copy,Debug,Default)]
pub struct PhoneControl {
    pub onset_seconds:Option<f64>,
    pub position:Option<f32>,
    pub activity:Option<f32>,
    pub strength:Option<f32>,
}
pub(super) fn from_owner(input:&OwnerInput)->Result<BTreeMap<PhoneSource,PhoneControl>> {
    let mut result=BTreeMap::new();
    for note in &input.notes {
        let Some(value)=note.attributes.get("phonemes") else{continue};
        let rows=value.as_array().ok_or_else(||VoiceError::new("Phoneme attributes must be an array"))?;
        let origin=input.tempo.seconds_at(GlobalBlick(note.onset.0+input.content_offset.0));
        for (phone_index,row) in rows.iter().enumerate() {
            let object=row.as_object().ok_or_else(||VoiceError::new("Phoneme attributes must be an object"))?;
            if let Some(key)=object.keys().find(|k|!matches!(k.as_str(),"leftOffset"|"position"|"activity"|"strength") && !(k.as_str()=="alt" && object[*k].as_i64()==Some(0))) {
                return Err(VoiceError::new(format!("Unknown phoneme attribute {key}")));
            }
            let read=|key:&str|->Result<Option<f32>> {
                match object.get(key).filter(|v|!v.is_null()) {
                    None=>Ok(None),Some(v)=>v.as_f64().map(|v|v as f32).filter(|v|v.is_finite())
                        .map(Some).ok_or_else(||VoiceError::new(format!("Invalid phoneme {key}"))),
                }
            };
            result.insert(PhoneSource{note_id:note.id,phone_index},PhoneControl {
                onset_seconds:read("leftOffset")?.map(|v|origin+f64::from(v)),
                position:read("position")?.map(|v|v.clamp(0.0,1.0)),
                activity:read("activity")?.map(|v|v.clamp(0.0,1.0)),

                strength:read("strength")?.map(|v|v.clamp(-1.0,1.0)),
            });
        }
    }
    Ok(result)
}

