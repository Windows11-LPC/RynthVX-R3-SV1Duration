type ParsedNotePhonemes = (Vec<f32>,Vec<f32>,Vec<u32>,Vec<Option<f32>>,Vec<f32>);

use std::sync::atomic::AtomicBool;
use crate::synthesis::{r1_std::pipeline::{self,StdBank,StdBankPaths,StdNote,StdControls,StdCurve},plan::{OwnerInput,GlobalBlick},voice::{Result,VoiceError}};
use super::{controls::Controls,NativeAudio,NativePhone};

pub(super) fn open(metadata:std::path::PathBuf,data:std::path::PathBuf,language_dir:std::path::PathBuf,renderer_library:std::path::PathBuf)->Result<StdBank> {
    StdBank::load(StdBankPaths {metadata,data,language_dir,renderer_library}).map_err(|error|VoiceError::new(error.to_string()))
}
pub(super) fn render(bank:&StdBank,input:&OwnerInput,cancel:&AtomicBool,emit:&mut super::stream::NativeObserver<'_>)->Result<NativeAudio> {
    let controls=Controls::new(input, false)?;
    if controls.parameters.consonant_strength!=0.0 || controls.parameters.consonant_duration!=0.0 {
        return Err(VoiceError::new("R1 STD consonant parameters are not supported"));
    }
    if controls.parameters.tone_shift!=0.0 || controls.automation.as_ref().is_some_and(|c|c.has("toneShift")) {
        return Err(VoiceError::new("R1 STD supports loudness, tension, breathiness, gender and voicing; tone shift is unavailable"));
    }
    let mut notes=Vec::new();let mut sources=Vec::new();let mut ui_strengths=Vec::new();
    for note in &input.notes {
        if note.attributes.get("muted").and_then(serde_json::Value::as_bool)==Some(true){continue;}
        let start=note.onset.0.checked_add(input.content_offset.0).ok_or_else(||VoiceError::new("STD note onset overflows"))?;
        let end=start.checked_add(note.duration).ok_or_else(||VoiceError::new("STD note end overflows"))?;
        let midi=note.pitch.checked_add(input.pitch_offset).filter(|p|(0..=127).contains(p)).ok_or_else(||VoiceError::new("STD note pitch exceeds MIDI range"))? as u8;
        let lyric=if !note.phonemes.trim().is_empty(){format!(".{}",note.phonemes.trim())}else if note.lyrics.trim().is_empty(){".a".into()}else{note.lyrics.clone()};
        let (dur_scales,strengths,alts,left_offsets,note_ui_strengths)=parse_note_phonemes(note)?;
        notes.push(StdNote {
            start_seconds:input.tempo.seconds_at(GlobalBlick(start)),
            end_seconds:input.tempo.seconds_at(GlobalBlick(end)),
            midi,
            lyric,
            even_syllable_duration:note.attributes.get("evenSyllableDuration").and_then(serde_json::Value::as_bool)!=Some(false),
            t_note_offset:note.attributes.get("tNoteOffset").and_then(serde_json::Value::as_f64).filter(|v|v.is_finite()).unwrap_or(0.0),
            dur_scales,
            strengths,
            alts,
            left_offsets,
        });
        sources.push(note.id);
        ui_strengths.push(note_ui_strengths);
    }
    if notes.is_empty(){return Err(VoiceError::new("STD phrase has no active notes"));}
    let hop=bank.frame_seconds();
    let origin=notes[0].start_seconds-1.0;
    let duration=notes.last().expect("active notes").end_seconds-origin+1.0;
    let count=(duration/hop).ceil() as usize+1;
    if count>200_000{return Err(VoiceError::new("R1 STD phrase is too long; split it at a rest"));}
    let curve=|key:&str,constant:f32,scale:f32|StdCurve {points:(0..count).map(|i|{
        let seconds=origin+i as f64*hop;
        let value=if matches!(key,"tension"|"breathiness"|"gender") {
            controls.expression(key,seconds,constant,1.2)
        }else if key=="voicing"{
            f64::from(controls.value("voicing",seconds,1.0).clamp(0.0,1.0))
        }else if key=="loudness"{
            f64::from(controls.loudness(seconds))
        }else{f64::from(constant+controls.value(key,seconds,0.0)*scale)};
        (seconds,value)}).collect()};
    let absolute_pitch=if let Some(pitch)=&controls.pitch {
        StdCurve {points:pitch.sample(origin,hop,count)?.into_iter().enumerate().map(|(i,value)|(origin+i as f64*hop,f64::from(value))).collect()}
    }else{StdCurve::default()};
    // The request window contains real score time before a delayed consonant.
    // Publication can trim this window later, but synthesis must retain it.
    let available_begin=input.tempo.seconds_at(input.publication_bounds().0).max(0.0);
    let request_origin=available_begin.max(notes[0].start_seconds-0.5).min(notes[0].start_seconds);
    let relaxed_pronunciation=input.voice.voice_property("relaxedPronunciation")
        .and_then(serde_json::Value::as_str)
        .and_then(|v|match v {"true"=>Some(true),"false"=>Some(false),_=>None});
    let european_pronunciation=input.voice.voice_property("europeanPronunciation")
        .and_then(serde_json::Value::as_str)==Some("true");
    let frozen=StdControls {
        request_origin_seconds:Some(request_origin),
        absolute_pitch,
        pitch_deviation:curve("pitchDelta",0.0,0.01),
        jitter:StdCurve {points:(0..count).map(|i| {
            let seconds=origin+i as f64*hop;
            (seconds,controls.jitter.sample(seconds))
        }).collect()},
        generated_pitch_shift:f64::from(controls.transpose),
        loudness:curve("loudness",controls.parameters.loudness,1.0),
        voicing:curve("voicing",1.0,1.0),
        tension:curve("tension",controls.parameters.tension,1.0),
        breathiness:curve("breathiness",controls.parameters.breathiness,1.0),
        gender:curve("gender",controls.parameters.gender,1.0),
        relaxed_pronunciation,
        european_pronunciation,
    };
    let mut audio_origin=0.0;
    let mut observer=|event:pipeline::RenderProgress<'_>| {
        use pipeline::RenderProgress as P;
        use super::stream::NativeEvent as E;
        let converted=match event {
            P::Stage(stage)=>E::Stage(match stage {0=>crate::synthesis::engine::RenderStage::Duration,
                1=>crate::synthesis::engine::RenderStage::Pitch,2=>crate::synthesis::engine::RenderStage::Timbre,_=>crate::synthesis::engine::RenderStage::Vocoder}),
            P::Prepared {origin,hop,rate,phones,failures,pitch}=>{
                audio_origin=origin;
                let mut counters=std::collections::BTreeMap::<usize,usize>::new();
                let phones=phones.iter().map(|p| {
                    let index=counters.entry(p.note_index).or_default();let token_index=*index;*index+=1;
                    let strength=ui_strengths.get(p.note_index).and_then(|s|s.get(token_index)).copied().unwrap_or(0.0);
                    NativePhone {note_id:sources.get(p.note_index).copied(),token_index,symbol:p.symbol.clone(),
                        start:p.start_seconds,end:p.start_seconds+p.duration_seconds,strength}
                }).collect();
                E::Prepared {origin,rate,hop,phones,pitch:pitch.to_vec(),errors:failures.iter().filter_map(|e|
                    sources.get(e.note_index).copied().map(|id|(id,e.message.clone()))).collect()}
            },
            P::Pcm {origin,samples}=>{
                if cancel.load(std::sync::atomic::Ordering::Acquire) {return Err(pipeline::StdError::Cancelled);}
                let first=((origin-audio_origin)*f64::from(bank.output_rate())).round() as usize;
                let values=samples.iter().enumerate().map(|(i,&v)|v*10.0f32.powf(
                    controls.loudness(audio_origin+(first+i) as f64/f64::from(bank.output_rate()))/20.0)).collect::<Vec<_>>();
                return emit(E::Pcm {origin,samples:&values}).map_err(|e|pipeline::StdError::Native(e.to_string()));
            }
        };
        emit(converted).map_err(|e|pipeline::StdError::Native(e.to_string()))
    };
    let output=pipeline::render(bank,&notes,&frozen,cancel,&mut observer).map_err(|error|VoiceError::new(error.to_string()))?;
    let mut samples=output.mono;
    for(i,sample)in samples.iter_mut().enumerate(){
        let db=controls.loudness(output.start_seconds+i as f64/f64::from(output.sample_rate));
        if !db.is_finite()||!(-48.0..=24.0).contains(&db){return Err(VoiceError::new("STD loudness exceeds -48..24 dB"));}
        *sample*=10.0f32.powf(db/20.0);
    }
    let mut counters=std::collections::BTreeMap::<usize,usize>::new();
    let phones=output.phonemes.into_iter().map(|phone|{
        let index=counters.entry(phone.note_index).or_default();let token_index=*index;*index+=1;
        let strength=ui_strengths.get(phone.note_index).and_then(|s|s.get(token_index)).copied().unwrap_or(0.0);
        NativePhone {note_id:sources.get(phone.note_index).copied(),token_index,symbol:phone.symbol,start:phone.start_seconds,end:phone.start_seconds+phone.duration_seconds,strength}
    }).collect();
    let note_errors=output.note_failures.into_iter().filter_map(|error|sources.get(error.note_index).copied().map(|id|(id,error.message))).collect();
    Ok(NativeAudio {samples,rate:output.sample_rate,origin:output.start_seconds,pitch_origin:output.start_seconds,pitch_hop:hop,pitch:output.pitch,phones,note_errors})
}

fn parse_note_phonemes(note:&crate::synthesis::plan::NoteInput)->Result<ParsedNotePhonemes> {
    let generated=note.extensions.get("systemAttributes");
    let sv1_array=|name:&str|->Result<Option<&[serde_json::Value]>> {
        let Some(value)=note.attributes.get(name).or_else(||generated.and_then(|g|g.get(name))) else {
            return Ok(None);
        };
        value.as_array().map(Vec::as_slice).map(Some)
            .ok_or_else(||VoiceError::new(format!("Invalid SV1 {name} array")))
    };
    let dur_arr=sv1_array("dur")?;
    let str_arr=sv1_array("strength")?;
    let alt_arr=sv1_array("alt")?;
    let rows=match note.attributes.get("phonemes") {
        Some(value)=>Some(value.as_array().ok_or_else(||VoiceError::new("Invalid R1 phonemes attribute"))?.as_slice()),
        None=>None,
    };
    let len=rows.map_or(0,<[_]>::len)
        .max(dur_arr.map_or(0,<[_]>::len))
        .max(str_arr.map_or(0,<[_]>::len))
        .max(alt_arr.map_or(0,<[_]>::len));
    let mut dur_scales=Vec::with_capacity(len);
    let mut strengths=Vec::with_capacity(len);
    let mut alts=Vec::with_capacity(len);
    let mut left_offsets=Vec::with_capacity(len);
    let mut ui_strengths=Vec::with_capacity(len);
    let read_f32=|arr:Option<&[serde_json::Value]>,idx:usize,default:f64,min:f64,name:&str|->Result<f64> {
        let Some(val)=arr.and_then(|a|a.get(idx)).filter(|v|!v.is_null()) else {return Ok(default);};
        let n=val.as_f64().filter(|n|n.is_finite()&&*n>=min)
            .ok_or_else(||VoiceError::new(format!("Invalid R1 {name} entry")))?;
        Ok(n)
    };
    for i in 0..len {
        dur_scales.push(read_f32(dur_arr,i,1.0,0.0,"dur")? as f32);
        let base_s=read_f32(str_arr,i,1.0,0.0,"strength")?;
        let base_alt=match alt_arr.and_then(|a|a.get(i)).filter(|v|!v.is_null()) {
            None=>0,
            Some(v)=>{
                let n=v.as_f64().filter(|n|n.is_finite()&&n.fract()==0.0&&*n>=0.0&&*n<=f64::from(i32::MAX))
                    .ok_or_else(||VoiceError::new("Invalid R1 alt entry"))?;
                n as u32
            }
        };
        let row=rows.and_then(|r|r.get(i)).and_then(serde_json::Value::as_object);
        let ui_s=row.and_then(|o|o.get("strength")).filter(|v|!v.is_null())
            .and_then(serde_json::Value::as_f64).filter(|v|v.is_finite());
        let ui_alt=row.and_then(|o|o.get("alt")).filter(|v|!v.is_null())
            .and_then(serde_json::Value::as_u64).and_then(|v|u32::try_from(v).ok());
        let left_offset=row.and_then(|o|o.get("leftOffset")).filter(|v|!v.is_null())
            .and_then(serde_json::Value::as_f64).filter(|v|v.is_finite()).map(|v|v as f32);
        strengths.push((base_s*(1.0+ui_s.unwrap_or(0.0))).max(0.0) as f32);
        ui_strengths.push(ui_s.unwrap_or(0.0) as f32);
        alts.push(ui_alt.unwrap_or(base_alt));
        left_offsets.push(left_offset);
    }
    Ok((dur_scales,strengths,alts,left_offsets,ui_strengths))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::synthesis::plan::{LocalBlick, NoteInput};
    use std::collections::BTreeMap;

    #[test]
    fn parse_note_phonemes_merges_sv1_arrays_and_ui_phoneme_edits() {
        let mut attributes = BTreeMap::new();
        attributes.insert("dur".into(), serde_json::json!([1.4, null]));
        attributes.insert("strength".into(), serde_json::json!([1.2, 0.8]));
        attributes.insert("alt".into(), serde_json::json!([1, 2]));
        attributes.insert("phonemes".into(), serde_json::json!([
            {"leftOffset": -0.015, "strength": 0.5, "alt": 3},
            {"leftOffset": 0.02}
        ]));
        let note = NoteInput {
            id: 1,
            onset: LocalBlick(0),
            duration: 100,
            pitch: 60,
            lyrics: "la".into(),
            phonemes: String::new(),
            musical_type: String::new(),
            attributes,
            extensions: BTreeMap::new(),
        };
        let (dur, strength, alt, left, ui_s) = parse_note_phonemes(&note).unwrap();
        assert_eq!(dur, vec![1.4, 1.0]);
        assert!((strength[0] - 1.8).abs() < 1e-5);
        assert!((strength[1] - 0.8).abs() < 1e-5);
        assert_eq!(alt, vec![3, 2]);
        assert_eq!(left, vec![Some(-0.015), Some(0.02)]);
        assert_eq!(ui_s, vec![0.5, 0.0]);
    }
}
