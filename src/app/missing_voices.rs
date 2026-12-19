use super::App;
use crate::editor::missing_voices::{Replacement, missing_voices, replace_voices};
use crate::model::Project;
use crate::ui::missing_voices::Row;

impl App {
    /// Whether opening `project` must go through the missing-voice check
    /// (the catalog is still scanning, or the project uses voices that are not installed).
    pub(super) fn needs_missing_voice_check(&self, project: &Project) -> bool {
        self.synthesis.library.is_scanning() || self.missing_voice_rows(project).is_some()
    }

    /// Rows for the "Missing Voices" dialog, or `None` when nothing is missing
    /// or no voice catalog is configured.
    pub(super) fn missing_voice_rows(&self, project: &Project) -> Option<Vec<Row>> {
        let catalog = self.synthesis.library.catalog()?;
        let rows: Vec<Row> = missing_voices(project, catalog)
            .into_iter()
            .map(|voice| Row { voice, replacement: None })
            .collect();
        (!rows.is_empty()).then_some(rows)
    }

    /// Applies the chosen replacements to `project`. Returns whether it changed.
    pub(super) fn apply_voice_replacements(&self, project: &mut Project, rows: Vec<Row>) -> bool {
        let replacements: Vec<_> = rows
            .into_iter()
            .filter_map(|row| {
                let entry = self.synthesis.library.entry(row.replacement.as_ref()?)?;
                Some((row.voice, Replacement::new(entry)?))
            })
            .collect();
        replace_voices(project, &replacements)
    }
}
