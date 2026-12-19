use crate::{model::Language,synthesis::{plan::{NoteInput,OwnerInput},voice::{VoiceFamily,Result}}};
#[derive(Clone,Copy,PartialEq)]
pub(super) struct Settings {pub relaxed:bool,pub european:bool}
impl Settings {
    pub fn new(input:&OwnerInput,inherited:Language,family:VoiceFamily)->Self {
        let setting=|key,default|match input.voice.voice_property(key).and_then(|v|v.as_str()) {
            Some("true")=>true,Some("false")=>false,_=>default,
        };
        Self {relaxed:matches!(family, VoiceFamily::Sv1 | VoiceFamily::Sv2) && setting("relaxedPronunciation",inherited==Language::English),
            european:setting("europeanPronunciation",false)}
    }
}
#[derive(PartialEq)]
pub(super) struct Key {
    notes:Vec<Note>,links:Vec<bool>,settings:Settings,inherited:Language,start:usize,len:usize,
}
#[derive(PartialEq)]
struct Note {
    id:u64,lyrics:String,phonemes:String,language:std::result::Result<Language,String>,
    xsampa:bool,even:bool,dictionary:Option<(Language,String,bool)>,duration:Option<i64>,
    dialect:crate::model::VietnameseDialect,
}
impl Key {
    #[expect(clippy::too_many_arguments, reason = "Native synthesis contract keeps independent signal inputs, output buffers and cancellation explicit")]
    pub fn new(notes:&[&NoteInput],joined:&[NoteInput],languages:&[Result<Language>],dictionary:Option<&crate::model::PronunciationDictionary>,
        inherited:Language,settings:Settings,start:usize,len:usize)->Self {
        let has_english=languages.iter().any(|l|l.as_ref().is_ok_and(|l|*l==Language::English));
        let has_spanish=languages.iter().any(|l|l.as_ref().is_ok_and(|l|*l==Language::Spanish));
        let settings=Settings{relaxed:settings.relaxed&&has_english,european:settings.european&&has_spanish};
        let rows=notes.iter().zip(joined).zip(languages).map(|((note,joined),language)| {
            let lang=language.as_ref().copied().map_err(ToString::to_string);
            let dictionary=super::super::dictionary_entry(joined,dictionary)
                .map(|(language,phones,xsampa)|(language,phones.to_owned(),xsampa));
            Note {id:note.id,lyrics:note.lyrics.clone(),phonemes:note.phonemes.clone(),language:lang,
                xsampa:note.attributes.get("phoneset").and_then(|v|v.as_str())==Some("xsampa"),
                even:note.attributes.get("evenSyllableDuration").and_then(|v|v.as_bool())!=Some(false),
                dictionary,duration:(settings.relaxed && language.as_ref().is_ok_and(|l|*l==Language::English)).then_some(note.duration),
                dialect:crate::model::VietnameseDialect::of(&note.attributes)}
        }).collect();
        let links=notes.windows(2).map(|pair|pair[0].onset.0.checked_add(pair[0].duration)==Some(pair[1].onset.0)).collect();
        Self {notes:rows,links,settings,inherited,start,len}
    }
}
