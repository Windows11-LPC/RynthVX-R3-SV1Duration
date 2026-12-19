use crate::{
    app::App,
    editor::RetakeSelection,
    model::{GroupRef, RetakeComponent},
    synthesis::{runtime::VoiceState, voice::VoiceFamily},
};
use eframe::egui::*;

#[derive(Clone, Copy)]
pub enum Target<'a> {
    Selection,
    Note { reference: &'a GroupRef, id: u64 },
}

pub fn label(id: u32) -> String {
    if id == 0 {
        crate::i18n::t("Default Take").into()
    } else {
        crate::lformat!("Take {id}")
    }
}

pub fn unavailable(app: &App, component: RetakeComponent) -> Option<&'static str> {
    unavailable_at(app, component, Target::Selection)
}

fn unavailable_at(
    app: &App,
    component: RetakeComponent,
    target: Target<'_>,
) -> Option<&'static str> {
    if matches!(target, Target::Selection)
        && (app.editor.selected.is_empty() || app.editor.active_ref().is_none())
    {
        return Some(crate::i18n::t(
            "Select notes in the piano roll to generate retakes",
        ));
    }
    if app.editor.is_editing() {
        return Some(crate::i18n::t("Finish the current edit first"));
    }
    if app.editor.current_track().is_instrument() {
        return (component == RetakeComponent::Duration).then(|| crate::i18n::t("Unavailable"));
    }
    if matches!(component, RetakeComponent::Pitch | RetakeComponent::PitchAndTimbre)
        && has_manual_notes(app, target)
    {
        return Some(crate::i18n::t("Pitch retakes are unavailable in Manual mode"));
    }
    let reason = match voice_family(app, target) {
        Some(VoiceFamily::R1Std | VoiceFamily::R2Std) => {
            Some(crate::i18n::t("This voice does not support AI retakes"))
        }
        Some(VoiceFamily::Sv2) => None,
        Some(VoiceFamily::Sv2Compatible | VoiceFamily::Sv1)
            if component == RetakeComponent::Duration =>
        {
            Some(crate::i18n::t(
                "First-generation voices support pitch and timbre retakes",
            ))
        }
        Some(VoiceFamily::Sv2Compatible | VoiceFamily::Sv1) => None,
        None => Some(crate::i18n::t("Select a voice for the current track first")),
    };
    reason.or_else(|| {
        let key = voice_selection(app, target)?;
        match app.synthesis.voice_state(&key) {
            VoiceState::Loaded(_) => None,
            VoiceState::Loading => Some(crate::i18n::t("Voice loading; please wait")),
            VoiceState::Failed(_) => Some(crate::i18n::t(
                "Failed to load voice; retry in the Voice panel",
            )),
            VoiceState::Unloaded => Some(crate::i18n::t("Load the current track's voice first")),
        }
    })
}

fn has_manual_notes(app: &App, target: Target<'_>) -> bool {
    if voice_family(app, target) != Some(VoiceFamily::Sv1) {
        return false;
    }
    let manual = |note: &crate::model::Note| {
        crate::model::Sv1NoteMode::from_note(note) == crate::model::Sv1NoteMode::Manual
    };
    match target {
        Target::Selection => app.editor.notes().iter()
            .any(|note| app.editor.selected.contains(&note.id) && manual(note)),
        Target::Note { reference, id } => app.editor.project.group(&reference.group_id)
            .is_some_and(|group| group.notes.iter().any(|note| note.id == id && manual(note))),
    }
}

fn voice_selection(
    app: &App,
    target: Target<'_>,
) -> Option<crate::synthesis::settings::VoiceSelection> {
    match target {
        Target::Selection => app.voice_selection(),
        Target::Note { reference, .. } => app
            .synthesis
            .resolve_voice(app.editor.current_track(), reference)
            .ok()
            .flatten(),
    }
}

fn voice_family(app: &App, target: Target<'_>) -> Option<VoiceFamily> {
    app.synthesis
        .library
        .entry(&voice_selection(app, target)?)?
        .family
}

pub fn create(app: &mut App, component: RetakeComponent) {
    create_at(app, component, Target::Selection);
}

fn create_at(app: &mut App, component: RetakeComponent, target: Target<'_>) {
    if let Some(reason) = unavailable_at(app, component, target) {
        app.status = reason.into();
        return;
    }
    let component = if component == RetakeComponent::All && has_manual_notes(app, target) {
        RetakeComponent::Timbre
    } else {
        component
    };
    let component =
        if app.editor.current_track().is_instrument() && component == RetakeComponent::All {
            RetakeComponent::PitchAndTimbre
        } else {
            component
        };
    let component = if component == RetakeComponent::All
        && matches!(
            voice_family(app, target),
            Some(VoiceFamily::Sv2Compatible | VoiceFamily::Sv1)
        ) {
        RetakeComponent::PitchAndTimbre
    } else {
        component
    };
    app.commit_lyric();
    let result = match target {
        Target::Selection => app.editor.create_retake(component),
        Target::Note { reference, id } => {
            app.editor
                .create_note_retake(&reference.group_id, id, component)
        }
    };
    report(app, result);
}

pub fn step(app: &mut App, direction: i32) {
    app.commit_lyric();
    let result = app.editor.step_retake(direction);
    report(app, result);
}

pub fn prune(app: &mut App) {
    prune_at(app, Target::Selection);
}

fn prune_at(app: &mut App, target: Target<'_>) {
    app.commit_lyric();
    let result = match target {
        Target::Selection => app.editor.prune_retakes(),
        Target::Note { reference, id } => app.editor.prune_note_retakes(&reference.group_id, id),
    };
    report(app, result);
}

fn select_at(app: &mut App, id: u32, target: Target<'_>) {
    app.commit_lyric();
    let result = match target {
        Target::Selection => app.editor.select_retake(id),
        Target::Note {
            reference,
            id: note,
        } => app.editor.select_note_retake(&reference.group_id, note, id),
    };
    report(app, result);
}

fn report(app: &mut App, result: Result<usize, String>) {
    match result {
        Ok(count) if count > 0 => app.status.clear(),
        Ok(_) => {}
        Err(error) => app.error = Some(error),
    }
}

pub fn commands(app: &mut App, ui: &mut Ui) {
    let reason = unavailable(app, RetakeComponent::All);
    let response = ui.add_enabled(
        reason.is_none(),
        Button::new(crate::i18n::t("Generate a New Take"))
            .shortcut_text(crate::ui::chrome::shortcut_text("Alt+T")),
    );
    if response.clicked() {
        create(app, RetakeComponent::All);
        ui.close();
    } else if let Some(reason) = reason {
        response.on_disabled_hover_text(crate::i18n::message(reason));
    }
    let selection = app.editor.retake_selection().ok().flatten();
    let can_next = selection.as_ref().is_some_and(|s| s.can_step(1));
    let next_resp = ui.add_enabled(
        can_next,
        Button::new(crate::i18n::t("Select the Next Take")),
    );
    if next_resp.clicked() {
        step(app, 1);
        ui.close();
    } else if !can_next {
        next_resp.on_disabled_hover_text(crate::i18n::t("No next take available"));
    }
    let can_prev = selection.as_ref().is_some_and(|s| s.can_step(-1));
    let prev_resp = ui.add_enabled(
        can_prev,
        Button::new(crate::i18n::t("Select the Previous Take")),
    );
    if prev_resp.clicked() {
        step(app, -1);
        ui.close();
    } else if !can_prev {
        prev_resp.on_disabled_hover_text(crate::i18n::t("No previous take available"));
    }
    let can_prune = selection.as_ref().is_some_and(|s| s.can_prune);
    let prune_resp = ui.add_enabled(
        can_prune,
        Button::new(crate::i18n::t("Crop to Active Takes"))
            .frame(false)
            .shortcut_text(crate::ui::chrome::shortcut_text("Shift+Alt+T")),
    );
    if prune_resp.clicked() {
        prune(app);
        ui.close();
    } else if !can_prune {
        prune_resp.on_disabled_hover_text(crate::i18n::t("No inactive retakes to crop"));
    }
}

pub fn choices(app: &mut App, ui: &mut Ui, selection: &RetakeSelection) {
    choices_at(app, ui, selection, Target::Selection);
}

pub fn choices_at(app: &mut App, ui: &mut Ui, selection: &RetakeSelection, target: Target<'_>) {
    if matches!(target, Target::Note { .. }) {
        let reason = unavailable_at(app, RetakeComponent::All, target);
        let response = ui.add_enabled(
            reason.is_none(),
            Button::new(crate::i18n::t("Generate a New Take")).frame(false),
        );
        if response.clicked() {
            create_at(app, RetakeComponent::All, target);
            ui.close();
        } else if let Some(reason) = reason {
            response.on_disabled_hover_text(crate::i18n::message(reason));
        }
    }
    let crop = ui.add_enabled(
        selection.can_prune,
        Button::new(crate::i18n::t("Crop to Active Takes"))
            .frame(false)
            .shortcut_text(crate::ui::chrome::shortcut_text("Shift+Alt+T")),
    );
    if crop.clicked() {
        prune_at(app, target);
        ui.close();
    }
    ui.separator();
    for take in &selection.takes {
        let active = selection.active_take_id == Some(take.id);
        let text = format!("{} {}", if active { "✓" } else { "  " }, label(take.id));
        if ui.selectable_label(active, text).clicked() {
            select_at(app, take.id, target);
            ui.close();
        }
    }
}

pub fn selector(app: &mut App, ui: &mut Ui, selection: &RetakeSelection) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        crate::ui::theme::dropdown("retake-choice")
            .width((ui.available_width() - 50.0).max(30.0))
            .selected_text(
                selection
                    .active_take_id
                    .map_or_else(|| crate::i18n::t("Multiple Takes").into(), label),
            )
            .show_ui(ui, |ui| choices(app, ui, selection))
            .response
            .on_hover_text(crate::lformat!(
                "Switch takes for {} selected notes",
                selection.note_count
            ));
        for (direction, text, tip) in [
            (-1, "‹", crate::i18n::t("Previous Take")),
            (1, "›", crate::i18n::t("Next Take")),
        ] {
            if ui
                .add_enabled(
                    selection.can_step(direction),
                    Button::new(text).min_size(vec2(22.0, 28.0)),
                )
                .on_hover_text(tip)
                .clicked()
            {
                step(app, direction);
            }
        }
    });
}
