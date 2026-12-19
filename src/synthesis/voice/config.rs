use std::collections::BTreeMap;

use serde::Serialize;

use super::{Result, VoiceError, VoiceFamily, archive::ResourceId};

pub(super) const CONFIGURATION_ID: ResourceId = ResourceId([
    0x21, 0x19, 0x4a, 0xe9, 0x56, 0x77, 0x3e, 0x78, 0x8d, 0x0e, 0x8c, 0xe2, 0xd3, 0x26, 0xbc, 0x44,
]);

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Sv1F0ModelConfig {
    pub temperature: f32,
    pub position_scale: f32,
    pub flagged_temperature_scale: f32,
    pub expressiveness_offset: f32,
    pub expressiveness_scale: f32,
    pub min_midi: i32,
    pub max_midi: i32,
    pub position_a: f32,
    #[serde(skip)]
    pub temperature_override: Option<f32>,
    #[serde(skip)]
    pub position_scale_override: Option<f32>,
    #[serde(skip)]
    pub flagged_temperature_scale_override: Option<f32>,
}

impl Default for Sv1F0ModelConfig {
    fn default() -> Self {
        Self {
            temperature: 0.8,
            position_scale: 1.0,
            flagged_temperature_scale: 0.7,
            expressiveness_offset: 0.0,
            expressiveness_scale: 1.0,
            min_midi: 36,
            max_midi: 79,
            position_a: 0.995,
            temperature_override: None,
            position_scale_override: None,
            flagged_temperature_scale_override: None,
        }
    }
}

impl Sv1F0ModelConfig {
    /// Resolve model wrapper `(temperature, position_scale, flagged_temperature_scale)`,
    /// preserving embedded `f0model-dds` binary defaults whenever `f0model-configs`
    /// left a slot unset (`_`).
    pub fn resolve_model_params(&self, payload: [f32; 3]) -> (f32, f32, f32) {
        (
            self.temperature_override.unwrap_or(payload[0]),
            self.position_scale_override.unwrap_or(payload[1]),
            self.flagged_temperature_scale_override.unwrap_or(payload[2]),
        )
    }

    pub fn parse(raw: Option<&str>) -> Result<Self> {
        let mut config = Self::default();
        let Some(raw) = raw else {
            return Ok(config);
        };
        let tokens: Vec<&str> = raw.split_whitespace().collect();
        if tokens.len() > 8 {
            return Err(VoiceError::new("SV1 f0model-configs has too many fields"));
        }
        let parse_f32 = |token: &str, non_negative: bool, label: &str| -> Result<f32> {
            let value = token
                .parse::<f32>()
                .map_err(|_| VoiceError::new(format!("Invalid SV1 {label} config value: {token}")))?;
            if !value.is_finite() || (non_negative && value < 0.0) {
                return Err(VoiceError::new(format!("Invalid SV1 {label} config value: {token}")));
            }
            Ok(value)
        };
        let parse_i32 = |token: &str, label: &str| -> Result<i32> {
            let value = token
                .parse::<i32>()
                .map_err(|_| VoiceError::new(format!("Invalid SV1 {label} config value: {token}")))?;
            if !(0..=127).contains(&value) {
                return Err(VoiceError::new(format!("Out-of-range SV1 {label} config value: {token}")));
            }
            Ok(value)
        };
        for (index, &token) in tokens.iter().enumerate() {
            if token == "_" {
                continue;
            }
            match index {
                0 => {
                    let value = parse_f32(token, true, "f0model-configs[0]")?;
                    config.temperature = value;
                    config.temperature_override = Some(value);
                }
                1 => {
                    let value = parse_f32(token, true, "f0model-configs[1]")?;
                    config.position_scale = value;
                    config.position_scale_override = Some(value);
                }
                2 => {
                    let value = parse_f32(token, true, "f0model-configs[2]")?;
                    config.flagged_temperature_scale = value;
                    config.flagged_temperature_scale_override = Some(value);
                }
                3 => config.expressiveness_offset = parse_f32(token, false, "f0model-configs[3]")?,
                4 => config.expressiveness_scale = parse_f32(token, true, "f0model-configs[4]")?,
                5 => config.min_midi = parse_i32(token, "f0model-configs[5]")?,
                6 => config.max_midi = parse_i32(token, "f0model-configs[6]")?,
                7 => config.position_a = parse_f32(token, true, "f0model-configs[7]")?,
                _ => unreachable!(),
            }
        }
        if config.min_midi > config.max_midi {
            return Err(VoiceError::new("SV1 f0model-configs min MIDI exceeds max MIDI"));
        }
        Ok(config)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Sv1VoiceFeatures {
    pub f0_vibmod: bool,
    pub f0_orn: bool,
    pub timbre_enhancement: bool,
    pub hdvm: bool,
    pub arpabet_twdw: bool,
    pub rap_languages: Vec<String>,
    pub musical_preference: String,
    pub f0_configs: Sv1F0ModelConfig,
}

impl Default for Sv1VoiceFeatures {
    fn default() -> Self {
        Self {
            f0_vibmod: false,
            f0_orn: false,
            timbre_enhancement: false,
            hdvm: false,
            arpabet_twdw: false,
            rap_languages: Vec::new(),
            musical_preference: "sing".to_owned(),
            f0_configs: Sv1F0ModelConfig::default(),
        }
    }
}

fn is_default_sv1_features(features: &Sv1VoiceFeatures) -> bool {
    *features == Sv1VoiceFeatures::default()
}

fn parse_rap_languages(raw: &str) -> Vec<String> {
    raw.split(|c: char| c.is_whitespace() || matches!(c, ',' | ';'))
        .filter(|part| !part.is_empty())
        .map(str::to_owned)
        .collect()
}

#[derive(Clone, Debug, Serialize)]
pub struct VoiceConfiguration {
    pub family: VoiceFamily,
    pub model_version: u8,
    pub f0_enhancement: Option<f32>,
    #[serde(default, skip_serializing_if = "is_default_sv1_features")]
    pub sv1_features: Sv1VoiceFeatures,
    pub name: String,
    pub version: String,
    pub vendor: String,
    pub default_language: String,
    pub supported_languages: Vec<String>,
    pub styles: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub hidden_styles: Vec<String>,
    #[serde(skip)]
    available_styles: Vec<String>,
    #[serde(skip)]
    styles_declared: bool,
    pub speakers: Vec<super::Speaker>,
    pub additional_fields: usize,
    pub parser_scope: &'static str,
    #[serde(skip)]
    _uninterpreted: BTreeMap<String, String>,
}

impl VoiceConfiguration {
    pub(super) fn standard(family:VoiceFamily,name:String,version:String,vendor:String,language:String)->Self {
        Self {family,model_version:family.model_version(),f0_enhancement:None,sv1_features:Sv1VoiceFeatures::default(),name,version,vendor,
            supported_languages:vec![language.clone()],default_language:language,
            styles:Vec::new(),hidden_styles:Vec::new(),available_styles:Vec::new(),styles_declared:false,
            speakers:Vec::new(),additional_fields:0,parser_scope:"RynthVX standard voice profile",
            _uninterpreted:BTreeMap::new()}
    }

    pub(super) fn from_materialized(name:String,version:String,vendor:String,language:String,f0:f32)->Result<Self> {
        let mut fields=BTreeMap::from([
            (".type".into(),"mu".into()),("f0model-configs".into(),"_ _ _ _ _ _ _ _".into()),
            (".feature_f0_vibmod".into(),"true".into()),
            (".name".into(),name),(".version".into(),version),(".vendor".into(),if vendor.is_empty(){"Flat".into()}else{vendor}),
            (".language".into(),language),(".feature_f0_enhancement".into(),f0.to_string()),
        ]);
        if fields[".version"].is_empty() {fields.insert(".version".into(),"0".into());}
        Self::from_nofs(fields)
    }

    pub fn additional_metadata(&self) -> &BTreeMap<String, String> { &self._uninterpreted }

    pub fn has_declared_vocal_modes(&self) -> bool { self.styles_declared }

    pub fn vocal_mode_names(&self) -> &[String] {
        &self.available_styles
    }

    pub fn is_hidden_vocal_mode(&self, name: &str) -> bool {
        self.hidden_styles.iter().any(|style| style == name)
    }

    pub(super) fn parse(bytes: &[u8]) -> Result<Self> {
        let text = std::str::from_utf8(bytes)
            .map_err(|_| VoiceError::new("Voice configuration is not UTF-8"))?;
        let mut fields = BTreeMap::new();

        for line in text.lines() {
            let (key, value) = line
                .split_once(' ')
                .filter(|(key, value)| !key.is_empty() && (!value.is_empty() || *key == "style_config"))
                .ok_or_else(|| VoiceError::new("Unsupported voice configuration line grammar"))?;
            if fields.insert(key.to_owned(), value.to_owned()).is_some() {
                return Err(VoiceError::new(
                    "Duplicate voice configuration field is unsupported",
                ));
            }
        }
        let model_version = match fields.remove("model-version").as_deref() {
            None | Some("1") => 1,
            Some("2") => 2,
            _ => return Err(VoiceError::new("Unsupported voice model-version")),
        };
        let name = take(&mut fields, "name")?;
        let version = take(&mut fields, "version")?;
        let vendor = take(&mut fields, "vendor")?;
        let default_language = take(&mut fields, "default_language")?;
        let supported_languages = take(&mut fields, "supported_languages")?
            .split_whitespace()
            .map(str::to_owned)
            .collect::<Vec<_>>();

        let declared_styles = fields.remove("style_config");
        let styles_declared = declared_styles.is_some();
        let styles: Vec<String> = match declared_styles {
            Some(styles) if model_version == 2 && styles.is_empty() => Vec::new(),
            Some(styles) => styles.split(',').map(str::to_owned).collect(),
            None => Vec::new(),
        };
        let speakers = fields
            .remove("subspeaker_config")
            .map(|text| super::Speaker::parse(&text))
            .transpose()?
            .unwrap_or_default();
        if !supported_languages.contains(&default_language) || styles.iter().any(String::is_empty) {
            return Err(VoiceError::new("Invalid voice language or style metadata"));
        }
        if styles.iter().any(|style| style.contains('=')) {
            return Err(VoiceError::new(
                "Extended voice style configuration grammar is not implemented",
            ));
        }
        if model_version == 2 && styles.iter().enumerate().any(|(i, name)| styles[..i].contains(name)) {
            return Err(VoiceError::new("Duplicate declared vocal-mode name"));
        }
        Ok(Self {
            family: if model_version == 1 {
                VoiceFamily::Sv2Compatible
            } else {
                VoiceFamily::Sv2
            },
            model_version,
            f0_enhancement: None,
            sv1_features: Sv1VoiceFeatures::default(),
            name,
            version,
            vendor,
            default_language,
            supported_languages,
            available_styles: styles.clone(),
            styles,
            hidden_styles: Vec::new(),
            styles_declared,
            speakers,
            additional_fields: fields.len(),
            parser_scope: "observed model-version 1/2 key-space-value grammar; extended style grammar and duplicate policy not recovered",
            _uninterpreted: fields,
        })
    }

    pub(super) fn resolve_embedded_styles(&mut self, basis_names: &[String]) -> Result<()> {
        if !self.styles_declared {
            self.styles = basis_names.to_vec();

            self.styles.sort();
        }
        self.hidden_styles = basis_names.iter()
            .filter(|name| !self.styles.contains(name)).cloned().collect();
        self.available_styles = self.styles.clone();
        self.available_styles.extend(self.hidden_styles.iter().cloned());
        Ok(())
    }

    pub(super) fn from_nofs(mut fields: BTreeMap<String, String>) -> Result<Self> {
        let kind = take(&mut fields, ".type")?;
        if !matches!(kind.as_str(), "mu" | "dds") {
            return Err(VoiceError::new(
                "This SV1 voice type is unsupported; only DDS AI voices are supported",
            ));
        }
        let f0_configs = Sv1F0ModelConfig::parse(fields.remove("f0model-configs").as_deref())?;
        let hdvm = fields.remove(".hdvm").is_some_and(|value| value == "true");
        let arpabet_twdw = fields.remove(".arpabet-twdw").is_some_and(|value| value == "true");
        // Check resource presence for these capability markers rather than parsing text as booleans.
        let f0_vibmod = fields.remove(".feature_f0_vibmod").is_some();
        let f0_orn = fields.remove(".feature_f0_orn").is_some();
        let timbre_enhancement = fields.remove(".feature_timbre_enhancement").is_some();
        let rap_languages = fields
            .remove(".feature_rap_languages")
            .map(|value| parse_rap_languages(&value))
            .unwrap_or_default();
        let musical_preference = fields
            .remove(".musical_preference")
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| "sing".to_owned());
        let name = take(&mut fields, ".name")?;
        let version = take(&mut fields, ".version")?;
        let vendor = take(&mut fields, ".vendor")?;
        let default_language = take(&mut fields, ".language")?;
        let supported_languages = match fields.remove(".multi") {
            Some(value) => value.split_whitespace().map(str::to_owned).collect(),
            None => vec![default_language.clone()],
        };
        let styles: Vec<String> = fields
            .remove(".timbre_styles")
            .unwrap_or_default()
            .split_whitespace()
            .map(str::to_owned)
            .collect();
        let f0_enhancement = fields
            .remove(".feature_f0_enhancement")
            .map(|value| {
                if value.is_empty() {
                    Ok(1.0)
                } else {
                    value
                        .parse::<f32>()
                        .map_err(|_| VoiceError::new("SV1 F0 enhancement is invalid"))
                }
            })
            .transpose()?;
        if name.is_empty()
            || vendor.is_empty()
            || version.parse::<super::VoiceRevision>().is_err()
            || !supported_languages.contains(&default_language)
            || f0_enhancement.is_some_and(|value| !value.is_finite() || value < 0.0)
        {
            return Err(VoiceError::new("SV1 voice configuration is invalid"));
        }
        Ok(Self {
            family: VoiceFamily::Sv1,
            model_version: 1,
            f0_enhancement,
            sv1_features: Sv1VoiceFeatures {
                f0_vibmod,
                f0_orn,
                timbre_enhancement,
                hdvm,
                arpabet_twdw,
                rap_languages,
                musical_preference,
                f0_configs,
            },
            name,
            version,
            vendor,
            default_language,
            supported_languages,
            available_styles: styles.clone(),
            styles,
            hidden_styles: Vec::new(),
            styles_declared: true,
            speakers: Vec::new(),
            additional_fields: fields.len(),
            parser_scope: "SV1 AI NOFS public metadata; DDS model family",
            _uninterpreted: fields,
        })
    }
}

#[cfg(test)]
mod mode_catalog_tests {
    use super::*;

    fn configuration(version: u8, styles: Option<&str>) -> Result<VoiceConfiguration> {
        let mut text = format!("model-version {version}\nname Test\nversion 1\nvendor Test\ndefault_language english\nsupported_languages english\n");
        if let Some(styles) = styles { text.push_str(&format!("style_config {styles}\n")); }
        VoiceConfiguration::parse(text.as_bytes())
    }

    fn basis() -> Vec<String> {
        ["Soulful", "Powerful", "Breathy", "Soft", "Resonant"].map(String::from).to_vec()
    }

    #[test]
    fn declared_catalogue_keeps_its_order_and_exposes_embedded_names() {
        let mut config = configuration(2, Some("Breathy,Resonant,Soulful,Powerful")).unwrap();
        config.resolve_embedded_styles(&basis()).unwrap();
        assert_eq!(config.styles, ["Breathy", "Resonant", "Soulful", "Powerful"]);
        assert!(!config.styles.iter().any(|name| name == "Soft"));
        assert_eq!(config.hidden_styles, ["Soft"]);
        assert_eq!(config.vocal_mode_names(), ["Breathy", "Resonant", "Soulful", "Powerful", "Soft"]);
    }

    #[test]
    fn empty_declaration_and_absent_declaration_discover_embedded_names() {
        let mut empty = configuration(2, Some("")).unwrap();
        empty.resolve_embedded_styles(&basis()).unwrap();
        assert!(empty.styles.is_empty());
        assert_eq!(empty.hidden_styles, basis());
        assert_eq!(empty.vocal_mode_names(), basis());
        let mut absent = configuration(2, None).unwrap();
        absent.resolve_embedded_styles(&basis()).unwrap();
        assert_eq!(absent.styles, ["Breathy", "Powerful", "Resonant", "Soft", "Soulful"]);
        assert_eq!(absent.vocal_mode_names(), absent.styles);
    }

    #[test]
    fn duplicate_and_extended_declared_syntax_is_not_silently_accepted() {
        assert!(configuration(2, Some("Soft,Soft")).is_err());
        assert!(configuration(2, Some("Soft=")).is_err());
    }

    #[test]
    fn declared_timbre_only_mode_is_not_rejected_by_f0_fallback() {
        let mut config = configuration(2, Some("TimbreOnly,Breathy")).unwrap();
        config.resolve_embedded_styles(&basis()).unwrap();
        assert_eq!(config.styles, ["TimbreOnly", "Breathy"]);
    }

    #[test]
    fn legacy_catalogue_preserves_declarations_and_discovers_embedded_names() {
        let mut config = configuration(1, Some("Legacy")).unwrap();
        config.resolve_embedded_styles(&basis()).unwrap();
        assert_eq!(config.styles, ["Legacy"]);
        assert_eq!(config.hidden_styles, basis());
        assert!(configuration(1, Some("")).is_err());
    }

    #[test]
    fn parses_sv1_f0_model_configs_and_feature_flags() {
        let parsed = Sv1F0ModelConfig::parse(Some("0.75 1.1 _ -0.25 1.25 40 84 0.99")).unwrap();
        assert_eq!(parsed.temperature, 0.75);
        assert_eq!(parsed.position_scale, 1.1);
        assert_eq!(parsed.flagged_temperature_scale, 0.7);
        assert_eq!(parsed.expressiveness_offset, -0.25);
        assert_eq!(parsed.expressiveness_scale, 1.25);
        assert_eq!(parsed.min_midi, 40);
        assert_eq!(parsed.max_midi, 84);
        assert_eq!(parsed.position_a, 0.99);
        assert_eq!(
            parsed.resolve_model_params([0.75, 0.9, 0.65]),
            (0.75, 1.1, 0.65)
        );

        assert!(Sv1F0ModelConfig::parse(Some("0.8 1 0.7 0 1 80 40 0.995")).is_err());
        assert!(Sv1F0ModelConfig::parse(Some("1 2 3 4 5 6 7 8 9")).is_err());

        let fields = BTreeMap::from([
            (".type".into(), "dds".into()),
            (".name".into(), "RapVoice".into()),
            (".version".into(), "100".into()),
            (".vendor".into(), "Test".into()),
            (".language".into(), "mandarin".into()),
            (".multi".into(), "mandarin english".into()),
            ("f0model-configs".into(), "0.85 _ 0.6 _ _ _ _ _".into()),
            (".feature_f0_vibmod".into(), String::new()),
            (".feature_f0_orn".into(), "1".into()),
            (".feature_timbre_enhancement".into(), "1".into()),
            (".feature_rap_languages".into(), "mandarin, english".into()),
            (".hdvm".into(), "true".into()),
            (".arpabet-twdw".into(), "true".into()),
            (".musical_preference".into(), "rap".into()),
        ]);
        let config = VoiceConfiguration::from_nofs(fields).unwrap();
        assert_eq!(config.sv1_features.f0_configs.temperature, 0.85);
        assert_eq!(config.sv1_features.f0_configs.flagged_temperature_scale, 0.6);
        assert!(config.sv1_features.f0_vibmod);
        assert!(config.sv1_features.f0_orn);
        assert!(config.sv1_features.timbre_enhancement);
        assert!(config.sv1_features.hdvm);
        assert!(config.sv1_features.arpabet_twdw);
        assert_eq!(config.sv1_features.rap_languages, ["mandarin", "english"]);
        assert_eq!(config.sv1_features.musical_preference, "rap");
        assert_eq!(config.supported_languages, ["mandarin", "english"]);
    }
}

fn take(fields: &mut BTreeMap<String, String>, key: &str) -> Result<String> {
    fields
        .remove(key)
        .ok_or_else(|| VoiceError::new(format!("Missing voice configuration field: {key}")))
}
