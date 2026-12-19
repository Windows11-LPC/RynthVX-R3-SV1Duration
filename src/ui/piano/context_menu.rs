use crate::{app::App, editor::NotePasteTarget};
use eframe::egui::*;

#[derive(Clone, Copy)]
pub(super) struct Context {
    pub at: i64,
    pub target: NotePasteTarget,
}

pub(super) fn prepare(
    app: &mut App,
    ui: &Ui,
    response: &Response,
    canvas: Rect,
    groups: &[super::scene::SceneGroup],
) {
    if !response.secondary_clicked() {
        return;
    }
    let Some(pointer) = response.interact_pointer_pos() else {
        return;
    };
    app.commit_lyric();
    app.editor.track_focus = false;
    crate::ui::lanes::parameter_deactivate(app);
    crate::ui::phonemes::phoneme_deactivate(app);
    let beat = crate::ui::timeline::beat_at(canvas, &app.view.piano, pointer.x);
    let at = crate::model::ticks(app.view.snap_beat(beat)).max(0);
    let target =
        if let Some((reference, note)) = super::scene::hit_note(app, groups, canvas, pointer) {
            app.editor.select_reference(app.editor.track, reference.id);
            if !app.editor.selected.contains(&note.id) {
                app.editor.selected = std::collections::BTreeSet::from([note.id]);
            }
            NotePasteTarget::Group(reference.id)
        } else if let Some(reference) = app.editor.group_at(crate::model::ticks(beat)) {
            app.editor.select_reference(app.editor.track, reference);
            NotePasteTarget::Group(reference)
        } else {
            app.editor.select_track(app.editor.track);
            NotePasteTarget::NewGroup
        };
    ui.ctx()
        .data_mut(|data| data.insert_temp(Id::new("piano-paste-context"), Context { at, target }));
}

pub(super) fn is_empty(ui: &Ui) -> bool {
    ui.ctx()
        .data(|data| data.get_temp::<Context>(Id::new("piano-paste-context")))
        .is_some_and(|context| context.target == NotePasteTarget::NewGroup)
}

pub(super) fn show(app: &mut App, ui: &mut Ui) {
    let context = ui
        .ctx()
        .data(|data| data.get_temp::<Context>(Id::new("piano-paste-context")))
        .unwrap_or(Context {
            at: app.editor.transport.position,
            target: app.editor.note_paste_target(),
        });
    if context.target == NotePasteTarget::NewGroup {
        if ui.button(crate::i18n::t("Insert New Group")).clicked() {
            app.commit_lyric();
            app.editor.add_group_at(app.editor.track, context.at);
            ui.close();
        }
        ui.separator();
        if ui
            .add_enabled(
                crate::ui::chrome::edit::can_paste_note_menu(app),
                Button::new(crate::i18n::t("Paste"))
                    .shortcut_text(crate::ui::chrome::shortcut_text("Ctrl+V")),
            )
            .clicked()
        {
            crate::ui::chrome::edit::request_note_paste_at(
                app,
                ui.ctx(),
                app.editor.track,
                context.at,
                context.target,
            );
            ui.close();
        }
        return;
    }

    let selected = !app.editor.selected.is_empty();
    if !app.editor.current_track().is_instrument()
        && ui
            .add_enabled(
                selected,
                Button::new(crate::i18n::t("Insert Lyrics..."))
                    .shortcut_text(crate::ui::chrome::shortcut_text("Ctrl+L")),
            )
            .clicked()
    {
        crate::ui::fill_lyrics::open(app);
        ui.close();
    }
    let mute_text = if app.editor.selected_notes_all_muted() {
        crate::i18n::t("Unmute Note")
    } else {
        crate::i18n::t("Mute Note")
    };
    if ui.add_enabled(selected, Button::new(mute_text)).clicked() {
        app.commit_lyric();
        app.editor.mute_selected();
        ui.close();
    }
    ui.separator();
    crate::ui::retakes::commands(app, ui);
    ui.separator();
    if ui
        .add_enabled(
            selected,
            Button::new(crate::i18n::t("Copy"))
                .shortcut_text(crate::ui::chrome::shortcut_text("Ctrl+C")),
        )
        .clicked()
    {
        crate::ui::chrome::edit::copy_note_menu(app, ui.ctx());
        ui.close();
    }
    if ui
        .add_enabled(
            selected,
            Button::new(crate::i18n::t("Cut"))
                .shortcut_text(crate::ui::chrome::shortcut_text("Ctrl+X")),
        )
        .clicked()
    {
        crate::ui::chrome::edit::cut_note_menu(app, ui.ctx());
        ui.close();
    }
    if ui
        .add_enabled(
            crate::ui::chrome::edit::can_paste_note_menu(app),
            Button::new(crate::i18n::t("Paste"))
                .shortcut_text(crate::ui::chrome::shortcut_text("Ctrl+V")),
        )
        .on_hover_text(crate::i18n::t("Paste at Clicked Position"))
        .clicked()
    {
        crate::ui::chrome::edit::request_note_paste_at(
            app,
            ui.ctx(),
            app.editor.track,
            context.at,
            context.target,
        );
        ui.close();
    }
    if ui
        .add_enabled(
            selected,
            Button::new(crate::i18n::t("Delete Selected Notes")),
        )
        .clicked()
    {
        app.commit_lyric();
        app.editor.delete_selected();
        ui.close();
    }
}
