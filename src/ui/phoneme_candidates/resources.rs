use crate::{
    app::App,
    model::{PhonemeCatalog, PhonemeFormat},
    synthesis::settings::{SynthesisSettings, VoiceSelection},
};
use eframe::egui::{Context, Id};
use std::{path::PathBuf, sync::Arc, time::SystemTime};

type SourceStamp = Vec<(PathBuf, u64, Option<SystemTime>)>;

struct Resources {
    directory: PathBuf,
    format: PhonemeFormat,
    stamp: Result<Arc<SourceStamp>, String>,
    catalog: Result<Arc<PhonemeCatalog>, String>,
}

#[derive(Clone)]
struct FrameResources {
    frame: u64,
    voice: Option<VoiceSelection>,
    settings: Arc<SynthesisSettings>,
    value: Result<Arc<Resources>, String>,
}

fn snapshot(app: &App) -> Result<Arc<Resources>, String> {
    let ctx = app.egui_context();
    let frame = ctx.cumulative_frame_nr();
    let voice = app.voice_selection();
    let settings = &app.synthesis.library.settings;
    let id = Id::new("phoneme-frame-resources");
    if let Some(cached) = ctx.data(|data| data.get_temp::<FrameResources>(id))
        && cached.frame == frame
        && cached.voice == voice
        && *cached.settings == *settings
    {
        return cached.value;
    }

    // Revalidate once per frame so external catalogue edits remain visible,
    // without repeating filesystem probes for every phone and note label.
    let value = (|| {
        let voice = voice.as_ref().ok_or(crate::i18n::t("PHONEME_DATA_REQUIRED"))?;
        let entry = app.synthesis.library.entry(voice).ok_or("No voice loaded")?;
        let version = settings.phoneme_version(entry).ok_or("No voice loaded")?;
        let directory = app.synthesis.dictionaries_for(voice)
            .ok_or(crate::i18n::t("PHONEME_DATA_REQUIRED"))?;
        let format = version.format();
        let stamp = PhonemeCatalog::source_stamp(&directory, format).map(Arc::new);
        let catalog = PhonemeCatalog::cached(&directory, format);
        Ok(Arc::new(Resources { directory, format, stamp, catalog }))
    })();
    ctx.data_mut(|data| data.insert_temp(id, FrameResources {
        frame,
        voice,
        settings: Arc::new(settings.clone()),
        value: value.clone(),
    }));
    value
}

pub(super) fn source_stamp(app: &App) -> Result<Arc<SourceStamp>, String> {
    snapshot(app)?.stamp.clone()
}

pub(in crate::ui) fn resources(app: &App) -> Result<(PathBuf, PhonemeFormat), String> {
    let resources = snapshot(app)?;
    Ok((resources.directory.clone(), resources.format))
}

pub(in crate::ui) fn catalog(app: &App, _ctx: &Context) -> Result<Arc<PhonemeCatalog>, String> {
    snapshot(app)?.catalog.clone()
}

pub(in crate::ui) fn xsampa_enabled(app: &App) -> bool {
    !super::standard_voice(app)
        && snapshot(app).ok().and_then(|resources| resources.catalog.clone().ok())
            .is_some_and(|catalog| catalog.uses_system_symbols())
}
