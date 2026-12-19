use super::App;
use crate::{model::PitchControl, synthesis::voice::VoiceFamily};
use rynthvx::clipboard::{self, Content};

impl App {
    pub(crate) fn paste_text(&mut self, text: &str, at: i64) -> Result<usize, String> {
        self.paste_content(clipboard::read(text)?, at)
    }

    pub(crate) fn paste_content(&mut self, data: Content, at: i64) -> Result<usize, String> {
        let linked = self.preferences.editor.group_paste == crate::ui::settings::GroupPaste::Linked;
        self.paste_content_with_group_mode(data, at, linked)
    }

    pub(crate) fn paste_content_with_group_mode(
        &mut self,
        data: Content,
        at: i64,
        linked: bool,
    ) -> Result<usize, String> {
        self.paste_content_into(data, at, linked, self.editor.note_paste_target())
    }

    pub(crate) fn paste_content_into(
        &mut self,
        mut data: Content,
        at: i64,
        linked: bool,
        target: crate::editor::NotePasteTarget,
    ) -> Result<usize, String> {
        if let Some(&source_track) = data.tracks.first()
            && data.tracks.iter().all(|track| *track == source_track)
            && let Some(index) = self
                .editor
                .project
                .tracks
                .iter()
                .position(|track| track.id == self.editor.track)
        {
            data.tracks.fill(index);
        }
        let runtime = &self.synthesis;
        self.editor.paste_content_checked(data, at, linked, target, &|editor,data,at,target| {
            let point=data.pitch_controls.iter().any(|control|matches!(control,PitchControl::Point(_)));
            let has=|key:&str|data.parameters.get(key).is_some_and(|curve|!curve.points.is_empty());
            if !point&&!has("toneShift")&&!has("voicing") {return Ok(());}
            let Some(reference)=editor.paste_destination(data,at,target)? else {return Ok(());};
            if editor.current_track().is_instrument() {return Ok(());}
            let selected=runtime.resolve_voice(editor.current_track(),reference)?;
            let family=selected.as_ref().and_then(|key|runtime.library.entry(key)).and_then(|entry|entry.family);
            if point&&family.is_some_and(|family|family!=VoiceFamily::Sv2) {
                return Err(crate::i18n::t("Pitch control points are not supported for this voice; use freehand pitch instead").into());
            }
            if family.is_some_and(VoiceFamily::is_standard)&&has("toneShift") {
                return Err(crate::i18n::t("Tone shift is unavailable for this voice").into());
            }
            Ok(())
        })
    }
}
