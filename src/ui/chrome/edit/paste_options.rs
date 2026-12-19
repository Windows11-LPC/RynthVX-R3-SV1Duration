use crate::{
    app::App,
    ui::settings::{GroupPaste, PastePosition},
};
use eframe::egui::*;

#[derive(Clone)]
struct Pending {
    text: String,
    ask_position: bool,
    ask_groups: bool,
    playhead: i64,
    screen: Option<i64>,
    use_screen: bool,
    linked: bool,
    target: crate::editor::NotePasteTarget,
}
fn id() -> Id {
    Id::new("paste-options")
}

pub(super) fn queue(
    app: &App,
    ctx: &Context,
    text: &str,
    target: crate::editor::NotePasteTarget,
    placement: Option<i64>,
) -> bool {
    let Ok(content) = rynthvx::clipboard::read(text) else {
        return false;
    };
    let ask_position = placement.is_none()
        && !content.notes.is_empty()
        && app.preferences.editor.paste_position == PastePosition::NotSet;
    let merges_groups = match target {
        crate::editor::NotePasteTarget::Group(_) => true,
        crate::editor::NotePasteTarget::AtPosition => app
            .editor
            .group_at(placement.unwrap_or(app.editor.transport.position))
            .is_some(),
        crate::editor::NotePasteTarget::NewGroup => false,
    };
    let ask_groups = !content.groups.is_empty()
        && !merges_groups
        && app.preferences.editor.group_paste == GroupPaste::NotSet;
    if !ask_position && !ask_groups {
        return false;
    }
    let copied =
        ctx.data(|data| data.get_temp::<(String, f64)>(Id::new("clipboard-screen-position")));
    let start = if app.editor.group_focus {
        app.view.arrangement.start
    } else {
        app.view.piano.start
    };
    let screen = copied
        .filter(|(source, _)| source == text)
        .map(|(_, offset)| crate::model::ticks((start + offset).max(0.0)));
    let pending = Pending {
        text: text.into(),
        ask_position,
        ask_groups,
        playhead: placement.unwrap_or(app.editor.transport.position),
        screen,
        use_screen: placement.is_none()
            && app.preferences.editor.paste_position == PastePosition::ScreenPosition,
        linked: app.preferences.editor.group_paste == GroupPaste::Linked,
        target,
    };
    ctx.data_mut(|data| data.insert_temp(id(), pending));
    ctx.request_repaint();
    true
}

pub(super) fn show(app: &mut App, ctx: &Context) -> bool {
    let Some(mut pending) = ctx.data(|data| data.get_temp::<Pending>(id())) else {
        return false;
    };
    let mut apply = false;
    let mut cancel = false;
    Modal::new(id()).show(ctx, |ui| {
        ui.heading(crate::i18n::t("Paste"));
        if pending.ask_position {
            ui.radio_value(
                &mut pending.use_screen,
                false,
                crate::i18n::t("Paste at playhead"),
            );
            ui.add_enabled_ui(pending.screen.is_some(), |ui| {
                ui.radio_value(
                    &mut pending.use_screen,
                    true,
                    crate::i18n::t("Paste at the same screen position"),
                );
            });
        }
        if pending.ask_groups {
            ui.radio_value(
                &mut pending.linked,
                true,
                crate::i18n::t("Paste as linked groups"),
            );
            ui.radio_value(
                &mut pending.linked,
                false,
                crate::i18n::t("Paste as separate copies"),
            );
        }
        ui.horizontal(|ui| {
            apply = ui.button(crate::i18n::t("Paste")).clicked();
            cancel = ui.button(crate::i18n::t("Cancel")).clicked();
        });
        cancel |= ui.input(|input| input.key_pressed(Key::Escape));
    });
    if apply || cancel {
        ctx.data_mut(|data| data.remove::<Pending>(id()));
        if apply {
            let at = if pending.use_screen {
                pending.screen.unwrap_or(pending.playhead)
            } else {
                pending.playhead
            };
            let result = rynthvx::clipboard::read(&pending.text)
                .and_then(|data| app.paste_content_into(data, at, pending.linked, pending.target));
            super::report_paste(app, result);
        }
    } else {
        ctx.data_mut(|data| data.insert_temp(id(), pending));
    }
    true
}
