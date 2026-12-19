use super::SynthesisSettings;
use crate::{model::PhonemeFormat, synthesis::voice::{VoiceCatalogEntry, VoiceConfiguration, VoiceFamily, VoiceRevision}};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PhonemeVersion { R1Std, R2Std, R2Ai, R2AiFlat, R3Ai, R3Ai2Earlier, R3Ai2, R3Ai2Beta2041, R3Ai2Beta2051, R3Ai2Beta2052 }
impl PhonemeVersion {
    pub const ALL:[Self;10]=[Self::R1Std,Self::R2Std,Self::R2Ai,Self::R2AiFlat,Self::R3Ai,Self::R3Ai2Earlier,Self::R3Ai2,Self::R3Ai2Beta2041,Self::R3Ai2Beta2051,Self::R3Ai2Beta2052];
    pub const BETA:[Self;3]=[Self::R3Ai2Beta2051,Self::R3Ai2Beta2052,Self::R3Ai2Beta2041];
    pub fn label(self)->&'static str {match self {
        Self::R1Std=>"R1 STD",Self::R2Std=>"R2 STD",Self::R2Ai=>"R2 AI",
        Self::R2AiFlat=>"R2 AI Flat",Self::R3Ai=>"R3 AI",
        Self::R3Ai2Earlier=>"R3 AI 2 (<204b1)",Self::R3Ai2=>"R3 AI 2 (≥205)",
        Self::R3Ai2Beta2041=>"R3 AI 2 (204b1)",Self::R3Ai2Beta2051=>"R3 AI 2 (205b1)",Self::R3Ai2Beta2052=>"R3 AI 2 (205b2)"}}
    pub fn entry(entry:&VoiceCatalogEntry)->Option<Self> {
        if matches!(entry.availability, crate::synthesis::voice::VoiceAvailability::IndependentTiming) {
            return Some(Self::R3Ai2);
        }
        Self::family(entry.family?,entry.database_id.starts_with("flat:"),entry.revision)
    }
    pub fn configuration(config:&VoiceConfiguration,flat:bool)->Result<Self,String> {
        Self::family(config.family,flat,config.version.parse()?)
            .ok_or_else(||format!("{}: {}",config.version,crate::i18n::t("PHONEME_DATA_REQUIRED")))
    }
    pub fn format(self)->PhonemeFormat {match self {
        Self::R3Ai2Earlier|Self::R3Ai2Beta2041=>PhonemeFormat::Original,
        Self::R3Ai2|Self::R3Ai2Beta2051|Self::R3Ai2Beta2052=>PhonemeFormat::System,
        _=>PhonemeFormat::Auto,
    }}
    pub fn family(family:VoiceFamily,flat:bool,revision:VoiceRevision)->Option<Self> {match family {
        VoiceFamily::R1Std=>Some(Self::R1Std),VoiceFamily::R2Std=>Some(Self::R2Std),
        VoiceFamily::Sv1 if flat=>Some(Self::R2AiFlat),
        VoiceFamily::Sv1=>Some(Self::R2Ai),VoiceFamily::Sv2Compatible=>Some(Self::R3Ai),
        VoiceFamily::Sv2 if revision==VoiceRevision::beta(204,1)=>Some(Self::R3Ai2Beta2041),
        VoiceFamily::Sv2 if revision==VoiceRevision::beta(205,1)=>Some(Self::R3Ai2Beta2051),
        VoiceFamily::Sv2 if revision==VoiceRevision::beta(205,2)=>Some(Self::R3Ai2Beta2052),
        VoiceFamily::Sv2 if revision<VoiceRevision::beta(204,1)=>Some(Self::R3Ai2Earlier),
        VoiceFamily::Sv2 if revision>=VoiceRevision::release(205)=>Some(Self::R3Ai2),
        VoiceFamily::Sv2=>None}}
}
#[derive(Clone,Debug,Default,PartialEq,Eq,Serialize,Deserialize)]
#[serde(default,deny_unknown_fields)]
pub struct PhonemeData {
    pub r1_std:Option<PathBuf>,pub r2_std:Option<PathBuf>,pub r2_ai:Option<PathBuf>,
    pub r2_ai_flat:Option<PathBuf>,pub r3_ai:Option<PathBuf>,
    pub r3_ai_2_earlier:Option<PathBuf>,pub r3_ai_2:Option<PathBuf>,
    pub r3_ai_2_204b1:Option<PathBuf>,pub r3_ai_2_205b1:Option<PathBuf>,pub r3_ai_2_205b2:Option<PathBuf>,
}
impl PhonemeData {
    pub fn get(&self,version:PhonemeVersion)->Option<&Path> {match version {
        PhonemeVersion::R1Std=>&self.r1_std,PhonemeVersion::R2Std=>&self.r2_std,
        PhonemeVersion::R2Ai=>&self.r2_ai,PhonemeVersion::R2AiFlat=>&self.r2_ai_flat,
        PhonemeVersion::R3Ai=>&self.r3_ai,PhonemeVersion::R3Ai2Earlier=>&self.r3_ai_2_earlier,
        PhonemeVersion::R3Ai2=>&self.r3_ai_2,
        PhonemeVersion::R3Ai2Beta2041=>&self.r3_ai_2_204b1,PhonemeVersion::R3Ai2Beta2051=>&self.r3_ai_2_205b1,
        PhonemeVersion::R3Ai2Beta2052=>&self.r3_ai_2_205b2}.as_deref().filter(|p|!p.as_os_str().is_empty())}

    /// Resolves the configured folder for `version`, stepping into `clf-data` or `clf-data2`
    /// when the user selected the parent application directory.
    pub fn resolve(&self, version: PhonemeVersion) -> Option<PathBuf> {
        let configured = self.get(version)?;
        Some(resolve_phoneme_directory(version, configured))
    }

    pub fn set(&mut self,version:PhonemeVersion,path:Option<PathBuf>) {let field=match version {
        PhonemeVersion::R1Std=>&mut self.r1_std,PhonemeVersion::R2Std=>&mut self.r2_std,
        PhonemeVersion::R2Ai=>&mut self.r2_ai,PhonemeVersion::R2AiFlat=>&mut self.r2_ai_flat,
        PhonemeVersion::R3Ai=>&mut self.r3_ai,PhonemeVersion::R3Ai2Earlier=>&mut self.r3_ai_2_earlier,
        PhonemeVersion::R3Ai2=>&mut self.r3_ai_2,
        PhonemeVersion::R3Ai2Beta2041=>&mut self.r3_ai_2_204b1,PhonemeVersion::R3Ai2Beta2051=>&mut self.r3_ai_2_205b1,
        PhonemeVersion::R3Ai2Beta2052=>&mut self.r3_ai_2_205b2};*field=path;}
}

fn prefers_v2_data(version: PhonemeVersion) -> bool {
    matches!(
        version,
        PhonemeVersion::R3Ai2 | PhonemeVersion::R3Ai2Beta2051 | PhonemeVersion::R3Ai2Beta2052
    )
}

fn has_phoneme_files(version: PhonemeVersion, directory: &Path) -> bool {
    if !directory.is_dir() {
        return false;
    }
    if prefers_v2_data(version) {
        return directory.join("phoneme-table.tsv").is_file();
    }
    if version == PhonemeVersion::R2AiFlat {
        return [
            "japanese-romaji-phones.data",
            "english-arpabet-phones.data",
            "japanese-romaji-phones.txt",
            "phoneme-table.tsv",
        ]
        .iter()
        .any(|name| directory.join(name).is_file());
    }
    if version == PhonemeVersion::R1Std {
        return crate::synthesis::r1_std::pipeline::bank::R1_PHONE_TABLES
            .iter()
            .any(|name| directory.join(name).is_file());
    }
    [
        "japanese-romaji-phones.txt",
        "english-arpabet-phones.txt",
        "mandarin-xsampa-phones.txt",
        "phoneme-table.tsv",
    ]
    .iter()
    .any(|name| directory.join(name).is_file())
}

fn resolve_phoneme_directory(version: PhonemeVersion, configured: &Path) -> PathBuf {
    if has_phoneme_files(version, configured) {
        return configured.to_path_buf();
    }
    let subdirs = if prefers_v2_data(version) {
        ["clf-data2", "clf-data"]
    } else {
        ["clf-data", "clf-data2"]
    };
    for sub in subdirs {
        let candidate = configured.join(sub);
        if has_phoneme_files(version, &candidate) {
            return candidate;
        }
    }
    configured.to_path_buf()
}
impl SynthesisSettings {
    pub fn converter_for(&self,entry:&VoiceCatalogEntry)->Result<Option<&Path>,String> {
        let Some(family)=entry.family else {return Ok(None)};
        self.phone_conversion_for(family,entry.revision)
    }
    pub fn phone_conversion_for(&self,family:VoiceFamily,revision:VoiceRevision)->Result<Option<&Path>,String> {
        let supported = family == VoiceFamily::Sv2Compatible
            || family == VoiceFamily::Sv2
                && matches!(PhonemeVersion::family(family, false, revision),
                    Some(PhonemeVersion::R3Ai2Earlier | PhonemeVersion::R3Ai2Beta2041));
        if !supported {return Ok(None)}
        // Missing overrides must not block discovery from the user's installed editor.
        Ok(self.phone_conversion.as_deref().filter(|path| path.is_file()))
    }
    pub fn phoneme_version(&self,entry:&VoiceCatalogEntry)->Option<PhonemeVersion> {
        let version=PhonemeVersion::entry(entry)?;
        Some(entry.family.map_or(version, |family| self.phoneme_version_for(family, version)))
    }
    pub(crate) fn phoneme_version_for(&self, family: VoiceFamily, version: PhonemeVersion) -> PhonemeVersion {
        if family == VoiceFamily::Sv2
            && matches!(version, PhonemeVersion::R3Ai2Earlier | PhonemeVersion::R3Ai2Beta2041 | PhonemeVersion::R3Ai2)
            && self.resolve_or_discover_phoneme_directory(PhonemeVersion::R3Ai2)
                .is_some_and(|path| path.join("phoneme-table.tsv").is_file())
        {
            return PhonemeVersion::R3Ai2;
        }
        let force_unified = self.experiments.phone_conversion || self.phone_conversion.is_some();
        if force_unified
            && matches!(version,PhonemeVersion::R3Ai|PhonemeVersion::R3Ai2Earlier|PhonemeVersion::R3Ai2
                |PhonemeVersion::R3Ai2Beta2041|PhonemeVersion::R3Ai2Beta2051|PhonemeVersion::R3Ai2Beta2052) {
            PhonemeVersion::R3Ai2
        } else {version}
    }
    pub fn phoneme_directory(&self, entry: &VoiceCatalogEntry) -> Option<PathBuf> {
        let version = self.phoneme_version(entry)?;
        self.resolve_or_discover_phoneme_directory(version)
    }

    pub fn resolve_or_discover_phoneme_directory(&self, version: PhonemeVersion) -> Option<PathBuf> {
        if let Some(configured) = self.phoneme_data.resolve(version)
            && has_phoneme_files(version, &configured)
        {
            return Some(configured);
        }
        let roots = self.phoneme_sources.iter().cloned()
            .chain(crate::synthesis::install::phonemes_folder().ok())
            .chain(self.scan_roots().into_iter().map(|(_, root)| root));
        for root in roots {
            let candidate = resolve_phoneme_directory(version, &root);
            if has_phoneme_files(version, &candidate) {
                return Some(candidate);
            }
        }
        if let Some(legacy_models) = self.r2_ai_flat_models.as_deref() {
            let candidate = resolve_phoneme_directory(version, legacy_models);
            if has_phoneme_files(version, &candidate) {
                return Some(candidate);
            }
        }
        self.phoneme_data.resolve(version)
    }

    pub fn require_phoneme_directory(&self, version: PhonemeVersion) -> Result<PathBuf, String> {
        self.resolve_or_discover_phoneme_directory(version)
            .filter(|p| p.is_dir())
            .ok_or_else(|| format!("{}: {}", version.label(), crate::i18n::t("PHONEME_DATA_REQUIRED")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn resolve_steps_into_clf_data_when_pointed_at_install_root() {
        let unique = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("rynthvx-phoneme-resolve-{unique}"));
        let clf = root.join("clf-data");
        let clf2 = root.join("clf-data2");
        fs::create_dir_all(&clf).unwrap();
        fs::create_dir_all(&clf2).unwrap();
        fs::write(clf.join("japanese-romaji-phones.data"), b"data").unwrap();
        fs::write(clf2.join("phoneme-table.tsv"), b"Language\tPhoneme (System)\n").unwrap();

        let data = PhonemeData {
            r2_ai_flat: Some(root.clone()),
            r3_ai_2: Some(root.clone()),
            ..Default::default()
        };
        assert_eq!(data.resolve(PhonemeVersion::R2AiFlat).as_deref(), Some(clf.as_path()));
        assert_eq!(data.resolve(PhonemeVersion::R3Ai2).as_deref(), Some(clf2.as_path()));

        let settings = SynthesisSettings {
            voice_sources: vec![root.clone()],
            ..Default::default()
        };
        assert_eq!(
            settings.resolve_or_discover_phoneme_directory(PhonemeVersion::R2AiFlat).as_deref(),
            Some(clf.as_path())
        );

        let _ = fs::remove_dir_all(&root);
    }
}
