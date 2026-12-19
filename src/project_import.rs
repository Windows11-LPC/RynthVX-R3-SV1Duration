use std::{path::{Path,PathBuf},process::Command};
use serde::Deserialize;
use crate::model::{Project,Track,InstrumentalTrack,AudioClip};
mod data;
pub mod musicxml;

pub const EXTENSIONS:&[&str]=&["svp","ixp","tlp","tlpx","vsqx","vpr","vsq","mid","midi","ust","ustx","ccs","xml","musicxml","mxl","s5p","dv","ppsf","tssln","ufdata","zip"];

pub fn supports(path: &Path) -> bool {
    path.extension().is_some_and(|extension| {
        EXTENSIONS.iter().any(|candidate| extension.eq_ignore_ascii_case(candidate))
    })
}

pub fn is_midi(path: &Path) -> bool {
    path.extension().is_some_and(|extension| {
        extension.eq_ignore_ascii_case("mid") || extension.eq_ignore_ascii_case("midi")
    })
}
#[derive(Deserialize)]
pub struct Asset {
    pub track_name:String,
    pub onset_blick:i64,
    pub existing_group:Option<String>,
    pub path:Option<PathBuf>,
    pub region:Option<serde_json::Value>,
    #[serde(default)]pub muted:bool,
}
pub struct Imported {
    pub project: Project,
    pub assets: Vec<Asset>,
    pub source: PathBuf,
    pub svp_source_version: Option<i32>,
    pub musicxml: bool,
}

impl Imported {
    pub fn needs_sv1_migration(&self) -> bool {
        self.svp_source_version
            .is_some_and(|version| version <= crate::storage::SV1_VERSION_MAX)
            && !crate::storage::sv1_migration::has_remembered_decision(&self.project)
    }
}

fn helper(action:&str,path:&Path,destination:Option<&Path>)->Result<serde_json::Value,String> {
    const BUNDLE:&[u8]=include_bytes!("../assets/project-import.mjs");
    let directory=crate::platform::config_directory()?.join("project-import");
    std::fs::create_dir_all(&directory).map_err(|e|e.to_string())?;
    let musicxml = directory.join("musicxml");
    std::fs::create_dir_all(&musicxml).map_err(|e| e.to_string())?;
    for (name, contents) in [
        ("xml.mjs", include_bytes!("../assets/musicxml/xml.mjs").as_slice()),
        ("expression.mjs", include_bytes!("../assets/musicxml/expression.mjs").as_slice()),
        ("score.mjs", include_bytes!("../assets/musicxml/score.mjs").as_slice()),
    ] {
        let path = musicxml.join(name);
        if std::fs::read(&path).ok().as_deref() != Some(contents) {
            crate::storage::atomic_write(&path, contents)?;
        }
    }
    let script=directory.join("convert.mjs");
    if std::fs::read(&script).ok().as_deref()!=Some(BUNDLE) {crate::storage::atomic_write(&script,BUNDLE)?;}
    let mut command=Command::new("node");
    command.arg(&script).arg(action).arg(path);
    if let Some(destination)=destination {command.arg(destination);}
    #[cfg(windows)]{
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    let output=command.output().map_err(|e|format!("Could not start the local project converter (Node.js 20 or newer is required): {e}"))?;
    if !output.status.success(){return Err(format!("Project conversion failed: {}",String::from_utf8_lossy(&output.stderr)));}
    serde_json::from_slice(&output.stdout).map_err(|e|format!("The converter returned an invalid result: {e}"))
}
pub fn convert(path:&Path)->Result<Imported,String> {
    if !supports(path) {
        return Err("PROJECT_UNSUPPORTED_FORMAT".into());
    }
    if crate::storage::ProjectFormat::from_path(path).is_some() {
        let loaded = crate::storage::load_with_meta(path)?;
        return Ok(Imported {
            musicxml: false,
            svp_source_version: loaded.needs_sv1_migration().then_some(loaded.source_version),
            project: loaded.project,
            assets: Vec::new(),
            source: path.into(),
        });
    }
    let result=helper("convert",path,None)?;
    let (project, svp_source_version) = if result["svp"].is_null() {
        (data::project(result["data"].clone())?, None)
    } else {
        let bytes=serde_json::to_vec(&result["svp"]).map_err(|e|e.to_string())?;
        let loaded = crate::storage::load_svp_bytes_with_meta(&bytes, path)?;
        let svp_version = loaded.needs_sv1_migration().then_some(loaded.source_version);
        (loaded.project, svp_version)
    };
    let assets=serde_json::from_value(result["assets"].clone()).map_err(|e|format!("Invalid archived audio information: {e}"))?;
    Ok(Imported{project,assets,source:path.into(),svp_source_version,musicxml:result["musicxml"] == true})
}
impl Imported {
    pub fn extract(&mut self,destination:&Path)->Result<PathBuf,String> {
        let result=helper("extract",&self.source,Some(destination))?;
        let files:Vec<Asset>=serde_json::from_value(result["files"].clone()).map_err(|e|e.to_string())?;
        for file in files {
            let path=file.path.ok_or("Archived audio lacks an extraction path")?;
            if let Some(group)=&file.existing_group {

                let clip=self.project.tracks.iter_mut().find(|t|&t.main_ref.group_id==group)
                    .and_then(|t|t.instrumental.as_mut()).and_then(|t|t.clip.as_mut())
                    .ok_or("An archived track reference does not exist")?;
                clip.path=path;
                continue;
            }
            let audio=crate::synthesis::instrumental::load(&path)?;
            let duration=audio.audio.duration_seconds();
            let onset_seconds=self.project.time.seconds_at(file.onset_blick);
            self.project.tracks.push(Track::new(self.project.tracks.len()));
            let track=self.project.tracks.last_mut().unwrap();
            track.name=file.track_name;
            track.instrumental=Some(InstrumentalTrack{clip:Some(AudioClip{path,onset_seconds,duration_seconds:duration,trim_begin_seconds:None,trim_end_seconds:None,bpm:0.0,alternative_bpms:Vec::new(),beat_locations:Vec::new()})});
            track.mixer.insert("mute".into(),file.muted.into());
            if let Some(region)=file.region {track.extra.insert("vprSourceRegion".into(),region);}
        }
        self.assets.clear();
        result["folder"].as_str().map(PathBuf::from).ok_or("Archived audio lacks a destination directory".into())
    }
}
