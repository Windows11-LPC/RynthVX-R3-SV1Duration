use super::App;
use crate::{model::Track, ui::state::Column};

impl App {
    /// Opens and focuses the Render side panel for audio mixdown/stem export.
    pub fn open_render_panel(&mut self) {
        self.view.open(Column::Render);
    }

    /// Exports the current project to a user-selected `.mid` file.
    pub fn export_midi(&mut self) {
        self.commit_lyric();
        self.editor.finish();
        let default_name = self.default_export_stem();
        let Some(path) = rfd::FileDialog::new()
            .set_title(crate::i18n::t("Export as Midi..."))
            .set_file_name(format!("{default_name}.mid"))
            .add_filter("MIDI (*.mid)", &["mid", "midi"])
            .save_file()
        else {
            return;
        };
        let path = if path.extension().is_some() {
            path
        } else {
            path.with_extension("mid")
        };
        let project = self.project_for_save();
        match rynthvx::midi::export::export_project(&path, &project) {
            Ok(()) => self.status = crate::lformat!("Exported MIDI: {}", path.display()),
            Err(error) => self.error = Some(error),
        }
    }

    /// Returns whether the currently active group can be exported as a `.ust` file.
    pub fn can_export_current_group_ust(&self) -> bool {
        self.editor.exportable_group_ref().is_some()
    }

    /// Exports the active (or first non-empty) group on the current track to a `.ust` file.
    pub fn export_current_group_ust(&mut self) {
        self.commit_lyric();
        self.editor.finish();
        let Some(reference) = self.editor.exportable_group_ref().cloned() else {
            self.error = Some(crate::i18n::t("No exportable notes in current group").into());
            return;
        };
        let default_name = self
            .editor
            .project
            .group(&reference.group_id)
            .map(|group| {
                self.editor
                    .current_track()
                    .group_display_name(group)
                    .into_owned()
            })
            .unwrap_or_else(|| self.default_export_stem());
        let Some(path) = rfd::FileDialog::new()
            .set_title(crate::i18n::t("Export current group as UST..."))
            .set_file_name(format!("{default_name}.ust"))
            .add_filter("UTAU Sequence Text (*.ust)", &["ust"])
            .save_file()
        else {
            return;
        };
        let path = if path.extension().is_some() {
            path
        } else {
            path.with_extension("ust")
        };
        let track: &Track = self.editor.current_track();
        match rynthvx::storage::ust_export::export_group_ust(
            &path,
            &self.editor.project,
            track,
            &reference,
        ) {
            Ok(()) => self.status = crate::lformat!("Exported UST: {}", path.display()),
            Err(error) => self.error = Some(error),
        }
    }

    fn default_export_stem(&self) -> String {
        self.path
            .as_ref()
            .and_then(|p| p.file_stem())
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| crate::i18n::t("untitled").to_owned())
    }
}
