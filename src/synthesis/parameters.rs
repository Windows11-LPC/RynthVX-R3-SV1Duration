use crate::model::Extra;
use super::{plan::VoiceInput, voice::{Result, VoiceError}};

#[expect(clippy::approx_constant, reason = "Native tone-shift bounds use four decimal places.")]
pub(crate) const TONE_RATIO_MIN: f32 = 0.7071;
#[expect(clippy::approx_constant, reason = "Native tone-shift bounds use four decimal places.")]
pub(crate) const TONE_RATIO_MAX: f32 = 1.4142;

#[derive(Clone,Copy)]
pub struct ParameterSpec {
    pub key:&'static str,
    pub label:&'static str,
    pub limit:f32,
    pub step:f32,
    pub unit:&'static str,
}

pub const VOICE_CONTROLS:[ParameterSpec;5]=[
    ParameterSpec{key:"paramLoudness",label:"Loudness",limit:12.0,step:0.1,unit:"dB"},
    ParameterSpec{key:"paramTension",label:"Tension",limit:1.0,step:0.005,unit:""},
    ParameterSpec{key:"paramBreathiness",label:"Breathiness",limit:1.0,step:0.005,unit:""},
    ParameterSpec{key:"paramGender",label:"Gender",limit:1.0,step:0.005,unit:""},
    ParameterSpec{key:"paramToneShift",label:"Tone Shift",limit:400.0,step:1.0,unit:"cents"},
];
pub const TUNING_CONTROLS:[ParameterSpec;2]=[
    ParameterSpec{key:"transposeCents",label:"Pitch Shift",limit:50.0,step:0.1,unit:"cents"},
    ParameterSpec{key:"transposeSemitones",label:"Key Shift",limit:12.0,step:1.0,unit:"semitones"},
];
pub const CONSONANT_CONTROLS:[ParameterSpec;2]=[
    ParameterSpec{key:"consonantStrength",label:"Strength",limit:0.5,step:0.0,unit:""},
    ParameterSpec{key:"consonantDuration",label:"Duration",limit:0.9,step:0.0,unit:""},
];

#[derive(Clone,Copy,Debug,Default,PartialEq)]
pub struct VoiceParameters {
    pub loudness:f32,
    pub tension:f32,
    pub breathiness:f32,
    pub gender:f32,
    pub tone_shift:f32,
    pub consonant_strength:f32,
    pub consonant_duration:f32,
}
impl VoiceParameters {
    pub fn from_input(input:&VoiceInput)->Result<Self> {
        let read=|key:&str|->Result<f32>{
            input.voice_property(key)
                .map_or(Ok(0.0),|v|v.as_f64().filter(|v|v.is_finite()&&v.abs()<=1_000_000.0)
                    .map(|v|v as f32).ok_or_else(||VoiceError::new(format!("Invalid voice.{key}"))))
        };
        Ok(Self {loudness:read("paramLoudness")?,tension:read("paramTension")?,
            breathiness:read("paramBreathiness")?,gender:read("paramGender")?,tone_shift:read("paramToneShift")?,
            consonant_strength:read("consonantStrength")?,consonant_duration:read("consonantDuration")?})
    }
}

#[derive(Clone,Copy,Debug)]
pub struct FrameParameters {
    pub shape_control:f32,
    pub primary_gain:f32,
    pub secondary_gain:f32,
    pub gender_ratio:f32,
    pub tone_ratio:f32,
}
pub fn frame(phrase:&crate::synthesis::score::PreparedPhrase,seconds:f64)->FrameParameters {
    sample(phrase.voice_parameters,phrase.automation.as_ref(),seconds)
}

pub fn needs_dds_effects(phrase: &crate::synthesis::score::PreparedPhrase) -> bool {
    let parameters = phrase.voice_parameters;
    parameters.loudness != 0.0 || parameters.tension != 0.0
        || parameters.breathiness != 0.0 || parameters.gender != 0.0
        || (phrase.sv1_controls.is_some() && phrase.mode_coefficients.is_some())
        || phrase.automation.as_ref().is_some_and(|curves| {
            ["loudness", "tension", "breathiness", "gender", "voicing"].iter().any(|name| curves.has(name))
        })
}
pub fn sample(p:VoiceParameters,curves:Option<&crate::synthesis::score::PreparedAutomation>,seconds:f64)->FrameParameters {
    let curve=|key:&str,default|curves.map_or(default,|c|c.value(key,seconds,default));
    let loudness=p.loudness+curve("loudness",0.0);
    let tension=p.tension+curve("tension",0.0);
    let breath=p.breathiness+curve("breathiness",0.0);
    let gender=p.gender+curve("gender",0.0);
    let tone=p.tone_shift+curve("toneShift",0.0);
    let primary_db=(loudness-6.0*tension)-5.5*breath.max(0.0);
    let secondary_db=loudness+7.5*breath;
    FrameParameters {
        shape_control:-tension.clamp(-1.0,1.0),
        primary_gain:curve("voicing",1.0).max(0.0)*10.0_f32.powf((f64::from(primary_db)/20.0) as f32),
        secondary_gain:10.0_f32.powf((f64::from(secondary_db)/20.0) as f32),
        gender_ratio:(-gender*0.5).exp(),
        tone_ratio:2.0_f32.powf(tone/1200.0).clamp(TONE_RATIO_MIN, TONE_RATIO_MAX),
    }
}

pub fn sample_sv1(p: VoiceParameters, curves: Option<&crate::synthesis::score::PreparedAutomation>, seconds: f64) -> FrameParameters {
    let mut parameters = sample(p, curves, seconds);
    let curve = |name| curves.map_or(0.0, |curves| curves.value(name, seconds, 0.0));
    let tension = f64::from(p.tension + curve("tension"));
    let loudness = f64::from(p.loudness + curve("loudness"));
    // Legacy tension response is asymmetric and includes a
    // small loudness term. R3 controls retain their own response.
    let amount = tension * if tension > 0.0 { 0.5 } else { 0.8 };
    parameters.shape_control = -((loudness / 12.0) * 0.1 + amount).clamp(-1.0, 1.0) as f32;
    parameters
}

pub fn local_loudness(options: &Extra) -> Result<f32> {
    let Some(value) = options.get("voice").and_then(|voice| voice.get("paramLoudness")) else { return Ok(0.0); };
    let value = value.as_f64().filter(|v| v.is_finite() && (-12.0..=12.0).contains(v))
        .ok_or_else(|| VoiceError::new("Loudness must be between -12 and 12 dB"))?;
    Ok(value as f32)
}

pub fn transpose(input:&VoiceInput)->Result<f32> {
    let value=|key:&str|->Result<f32>{
        let local=input.voice_property(key);
        match local {
            None=>Ok(0.0),
            Some(value)=>value.as_f64().filter(|v|v.is_finite() && v.abs()<=1_000_000.0)
                .map(|v|v as f32).ok_or_else(||VoiceError::new(format!("Invalid voice.{key}"))),
        }
    };
    Ok(value("transposeCents")?/100.0+value("transposeSemitones")?)
}
