mod weights;
pub(super) mod dds;
use super::{PcmComponents,RenderResult,RenderStage};
use crate::synthesis::{
    experiments::{BlendTarget,ExperimentControls},
    plan::OwnerInput,score::{LyricFrontend,PreparedPhrase,PreparedAutomation,SAMPLE_RATE},
    voice::{PreparedVoice,Result,VoiceError,VoiceFamily},
};

pub fn prepare_modes(voice:&PreparedVoice,input:&OwnerInput,phrase:&mut PreparedPhrase)->Result<()> {
    let settings=input.experiments.settings;
    if !settings.active(settings.random_styles) {return Ok(());}
    let mut controls=ExperimentControls::effective(&input.voice.instance_options,input.experiments.settings)?;
    controls.random_signed &= settings.negative_styles;
    if !controls.random_enabled {return Ok(());}
    controls.validate()?;
    let mut names=voice.vocal_modes.clone().unwrap_or_default();
    for member in voice.member_vocal_modes.iter() {names.extend(member.public_names.iter().cloned());}
    let random=controls.random_modes(&names);
    let range=settings.style_range();
    let modes=phrase.vocal_modes.get_or_insert_with(Default::default);
    for (name,extra) in random {
        let current=modes.entry(name).or_default();
        for (value,added) in [(&mut current.pitch,extra.pitch),(&mut current.timbre,extra.timbre),(&mut current.pronunciation,extra.pronunciation)] {
            *value=Some((value.unwrap_or(0.0)+added.unwrap_or(0.0)).clamp(range.0,range.1));
        }
    }
    Ok(())
}

pub fn needs_complete(input:&OwnerInput,family:VoiceFamily)->Result<bool> {
    let s=input.experiments.settings;
    if !s.enabled {return Ok(false);}
    let c=ExperimentControls::effective(&input.voice.instance_options,input.experiments.settings)?;
    c.validate()?;
    let active=c.voices.iter().map(|v|v.active(&input.automation,input.notes.iter().map(|n|&n.extensions))).collect::<Result<Vec<_>>>()?;
    let dds = &c.dds;
    let phone_mix = dds.phonemes.iter().any(|slot| !slot.token.trim().is_empty()
        && (slot.weight != 0.0 || input.automation.get(&format!("ddsPhoneMix_{}",slot.id))
            .is_some_and(|curve|curve.points.iter().any(|(_,value)|*value>0.0))));
    let tone_shift = family != VoiceFamily::Sv2
        && (crate::synthesis::parameters::VoiceParameters::from_input(&input.voice)?.tone_shift != 0.0
            || input.automation.get("toneShift").is_some_and(|curve|
                curve.points.iter().any(|(_,value)|*value!=0.0)));
    let dds_active = s.dds_controls && (dds.vocoder.is_some()
        || dds.output != crate::synthesis::experiments::ComponentOutput::Complete
        || dds.default_as_style || phone_mix || tone_shift);
    Ok(dds_active || (s.voice_blending && active.into_iter().any(|v|v)) || (s.component_effects
        && (c.harmonic_gain!=0.0 || c.aspiration_gain!=0.0 || c.ring_depth!=0.0)))
}

pub fn synthesize(voice:&PreparedVoice,identity:Option<u64>,input:&OwnerInput,
    phrase:&PreparedPhrase,_lexicon:&LyricFrontend,mut checkpoint:impl FnMut(RenderStage)->Result<()>)->Result<RenderResult> {
    voice.require_vocoder_override(input.experiments.settings.r2_vocoder)?;
    let controls=ExperimentControls::effective(&input.voice.instance_options,input.experiments.settings)?;
    controls.validate()?;
    let dds_enabled=input.experiments.settings.active(input.experiments.settings.dds_controls);
    let speaker_vectors=dds_enabled && voice.family!=VoiceFamily::Sv2 && controls.dds.speaker_vectors;
    let selected_vocoder=if dds_enabled && !voice.has_vocoder_override() {
        controls.dds.vocoder.as_ref().map(|key| {
            let source=input.experiments.sources.iter().find(|s|&s.voice==key).ok_or_else(||VoiceError::new("Selected vocoder voice is not loaded"))?;
            voice.with_vocoder(&source.prepared)
        }).transpose()?
    }else{None};
    let voice=selected_vocoder.as_ref().unwrap_or(voice);
    let mut sources=Vec::new();
    let curves=PreparedAutomation::for_experiments(input);
    if input.experiments.settings.voice_blending {
        for target in &controls.voices {
            if !target.active(&input.automation,input.notes.iter().map(|n|&n.extensions))? {continue;}
            let source=input.experiments.sources.iter().find(|s|s.voice==target.voice)
                .ok_or_else(||VoiceError::new("The blend voice is not loaded; check the selected voicebank revision and its synthesis context."))?;
            if source.prepared.family!=voice.family {return Err(VoiceError::new("Blend voices from the same generation."));}
            let member_id=target.speaker_id.or_else(||source.prepared.speakers.first().map(|s|s.id as i32));
            let selected=if let Some(id)=member_id {
                Some(source.prepared.member(source.prepared.speakers.iter().find(|s|s.id==id as usize)
                    .ok_or_else(||VoiceError::new("The selected choir member was not found."))?)?)
            }else{None};
            sources.push((target,source,selected));
        }
    }
    let mut primary=if controls.acoustic_blend && !speaker_vectors && !sources.is_empty() {
        let targets=sources.iter().map(|(t,s,member)|super::acoustic_mix::AcousticMixTarget {
            voice:member.as_ref().unwrap_or(&s.prepared),target:t,curves:curves.as_ref(),inherit_modes:t.inherit_modes,
        }).collect::<Vec<_>>();
        super::acoustic_mix::synthesize_acoustic_mix(voice,identity,phrase,&targets,dds_enabled.then_some((input,&controls.dds)),&mut checkpoint)?
    }else{
        let mut primary=if dds_enabled {dds::synthesize(voice,identity,input,phrase,&controls.dds,&mut checkpoint)?}
            else{super::synthesize(voice,identity,phrase,&mut checkpoint)?};
        let mut targets=Vec::new();
        for (target,source,member) in &sources {
            if speaker_vectors {continue;}
            let target_voice=member.as_ref().unwrap_or(&source.prepared);
            let identity=if target_voice.family.requires_identity() {Some(source.identity_override.unwrap_or_default())}else{None};
            let mut other=input.clone();
            other.experiments.sources.clear();
            for database in [&mut other.voice.database,&mut other.voice.track_default_database] {
                let fields=database.as_object_mut().ok_or_else(||VoiceError::new("Invalid target voice database options"))?;
                fields.insert("id".into(),serde_json::json!(source.voice.database_id));
                fields.insert("name".into(),serde_json::json!(source.name));
                fields.insert("version".into(),serde_json::json!(source.voice.revision.to_string()));
            }
            other.pitch_offset=other.pitch_offset.checked_add(target.transpose).ok_or_else(||VoiceError::new("Harmony pitch overflow"))?;
            other.voice.instance_options.remove("rynthvExperiments");
            if let Some(voice)=other.voice.instance_options.get_mut("voice").and_then(|v|v.as_object_mut()) {
                voice.insert("choirNumStems".into(),serde_json::json!(1));
            }
            if !target.inherit_modes {
                for options in [&mut other.voice.instance_options,&mut other.voice.track_default_options] {
                    if let Some(v)=options.get_mut("voice").and_then(|v|v.as_object_mut()) {v.remove("vocalModeParams");}
                }
                other.automation.retain(|key,_|!key.starts_with("vocalMode"));
            }
            let version=crate::synthesis::settings::PhonemeVersion::family(target_voice.family,
                source.voice.database_id.starts_with("flat:"),source.voice.revision)
                .ok_or_else(||VoiceError::new(crate::i18n::t("PHONEME_DATA_REQUIRED")))?;
            let settings=crate::synthesis::settings::SynthesisSettings::load().map_err(VoiceError::new)?;
            let conversion = settings.phone_conversion_for(target_voice.family, source.voice.revision)
                .map_err(VoiceError::new)?;
            let directory_version = settings.phoneme_version_for(target_voice.family, version);
            let directory = settings.require_phoneme_directory(directory_version).map_err(VoiceError::new)?;
            let mut frontend = if conversion.is_some() || directory_version == crate::synthesis::settings::PhonemeVersion::R3Ai2
                && version.format() == crate::model::PhonemeFormat::Original {
                let converter = crate::synthesis::phone_conversion::PhoneConversion::discover(&directory, conversion)?;
                LyricFrontend::with_conversion(&directory, &source.default_language, &source.supported_languages, converter)?
            } else {
                LyricFrontend::with_format(&directory, &source.default_language, &source.supported_languages, version.format())?
            };
            frontend.set_dictionary_voice(&source.voice.database_id,&source.voice.revision.to_string());
            let mut target_phrase=crate::synthesis::score::prepare_owner_for_voice(&other,&frontend,target_voice)?;
            if target.inherit_modes {target_phrase.vocal_modes=phrase.vocal_modes.clone();}
            let rendered=super::synthesize(target_voice,identity,&target_phrase,&mut checkpoint)?;
            targets.push((*target,rendered));
        }
        if !targets.is_empty() {mix_rendered(&mut primary,phrase,input,&targets,curves.as_ref())?;}
        primary
    };
    if input.experiments.settings.component_effects {apply_effects(&mut primary,phrase,&controls)?;}
    if dds_enabled && controls.dds.output!=crate::synthesis::experiments::ComponentOutput::Complete {
        use crate::synthesis::experiments::ComponentOutput;
        let pcm=&mut primary.state.components;
        if controls.dds.output==ComponentOutput::Harmonics {pcm.secondary=vec![0.0;pcm.secondary.len()].into();}
        else {pcm.primary=vec![0.0;pcm.primary.len()].into();}
        republish(&mut primary,phrase)?;
    }
    Ok(primary)
}

pub(super) fn weight_at(target:&BlendTarget,curves:Option<&PreparedAutomation>,time:f64)->f32 {
    let key=format!("voiceBlend_{}:{}",target.voice.database_id,target.voice.revision);
    (target.weight+curves.map_or(0.0,|c|c.value(&key,time,0.0))).clamp(0.0,1.0)
}

fn mix_rendered(primary:&mut RenderResult,phrase:&PreparedPhrase,input:&OwnerInput,targets:&[(&BlendTarget,RenderResult)],curves:Option<&PreparedAutomation>)->Result<()> {
    let local=targets.iter().map(|(target,_)|weights::LocalWeights::new(input,primary,target)).collect::<Result<Vec<_>>>()?;
    let keys:Vec<_>=targets.iter().map(|(target,_)|format!("voiceBlend_{}:{}",target.voice.database_id,target.voice.revision)).collect();
    let weight=|index:usize,time:f64| {
        let target=targets[index].0;
        (local[index].base(time,target.weight)+curves.map_or(0.0,|c|c.value(&keys[index],time,0.0))).clamp(0.0,1.0)
    };
    let rate=f64::from(SAMPLE_RATE);
    let streams=std::iter::once((&primary.state.components,None))
        .chain(targets.iter().map(|(t,r)|(&r.state.components,Some(*t)))).collect::<Vec<_>>();
    let first=streams.iter().map(|(p,_)|(p.start_seconds*rate).round() as i64).min().unwrap();
    let end=streams.iter().map(|(p,_)|(p.start_seconds*rate).round() as i64+p.frames() as i64).max().unwrap();
    let count=usize::try_from(end-first).map_err(|_|VoiceError::new("Blend timeline overflow"))?;
    if count>90_000*SAMPLE_RATE as usize/200 {return Err(VoiceError::new("The blend segment is too long."));}
    let layout = if streams.iter().any(|(pcm, _)| pcm.layout == crate::synthesis::audio::ChannelLayout::Stereo) {
        crate::synthesis::audio::ChannelLayout::Stereo
    } else {
        crate::synthesis::audio::ChannelLayout::Mono
    };
    let channels = layout.channels();
    let mut result=[vec![0.0;count * channels],vec![0.0;count * channels]];
    let [primary_mix, secondary_mix] = &mut result;
    for (i, (primary_sample, secondary_sample)) in primary_mix.iter_mut().zip(secondary_mix.iter_mut()).enumerate() {
        if i%4096==0 {crate::synthesis::execution::checkpoint()?;}
        let frame = i / channels;
        let channel = i % channels;
        let time=(first+frame as i64) as f64/rate;
        let total:f32=(0..targets.len()).map(|index|weight(index,time)).sum();
        for (index,(pcm,_)) in streams.iter().enumerate() {
            let weight=if index==0 {(1.0-total).max(0.0)}else{weight(index-1,time)/total.max(1.0)};
            let sample=first+frame as i64-(pcm.start_seconds*rate).round() as i64;
            if let Ok(sample)=usize::try_from(sample)&& sample<pcm.frames() {
                let input_channels = pcm.layout.channels();
                let sample = sample * input_channels + channel.min(input_channels - 1);
                let gain = if channels == 2 && input_channels == 1 { std::f32::consts::FRAC_1_SQRT_2 } else { 1.0 };
                *primary_sample += pcm.primary[sample]*weight*gain; *secondary_sample += pcm.secondary[sample]*weight*gain;
            }
        }
    }
    primary.state.components=PcmComponents {start_seconds:first as f64/rate,
        layout,
        primary:std::mem::take(&mut result[0]).into(),secondary:std::mem::take(&mut result[1]).into()};
    republish(primary,phrase)
}

fn apply_effects(output:&mut RenderResult,phrase:&PreparedPhrase,c:&ExperimentControls)->Result<()> {
    if c.harmonic_gain==0.0 && c.aspiration_gain==0.0 && c.ring_depth==0.0 {return Ok(());}
    let harmonic=10.0_f32.powf(c.harmonic_gain/20.0);let aspiration=10.0_f32.powf(c.aspiration_gain/20.0);
    let origin=output.state.components.start_seconds;
    output.state.components.primary=output.state.components.primary.iter().enumerate().map(|(i,v)| {
        let value=v*harmonic;
        if c.ring_depth==0.0 {value}else{let t=origin+(i / output.state.components.layout.channels()) as f64/f64::from(SAMPLE_RATE);
            value*(1.0-c.ring_depth+c.ring_depth*(std::f64::consts::TAU*f64::from(c.ring_frequency)*t).cos() as f32)}
    }).collect::<Vec<_>>().into();
    output.state.components.secondary=output.state.components.secondary.iter().map(|v|v*aspiration).collect::<Vec<_>>().into();
    republish(output,phrase)
}
fn republish(output:&mut RenderResult,phrase:&PreparedPhrase)->Result<()> {
    if output.state.components.primary.iter().chain(output.state.components.secondary.iter()).any(|v|!v.is_finite()) {
        return Err(VoiceError::new("Experimental audio contains nonfinite samples"));
    }
    output.audio=output.state.components.publish(phrase.visible_begin_seconds,phrase.visible_end_seconds)?;
    output.visuals.waveform=crate::synthesis::rendered::Waveform::new(&output.audio);
    Ok(())
}
