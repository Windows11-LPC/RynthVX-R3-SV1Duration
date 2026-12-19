use crate::{app::App, editor::NotePasteTarget, model::EntityId};
use eframe::egui::{Context, Event, Id, ViewportCommand};

#[derive(Clone, Copy)]
struct Request {
    track: EntityId,
    at: i64,
    target: NotePasteTarget,
    linked: Option<bool>,
}

fn request_id() -> Id {
    Id::new("editor-paste-target")
}

pub(crate) fn request_group_paste(
    app: &mut App,
    ctx: &Context,
    track: EntityId,
    at: i64,
    linked: bool,
) {
    request(
        app,
        ctx,
        Request {
            track,
            at,
            target: NotePasteTarget::NewGroup,
            linked: Some(linked),
        },
    );
}

pub(crate) fn request_note_paste_at(
    app: &mut App,
    ctx: &Context,
    track: EntityId,
    at: i64,
    target: NotePasteTarget,
) {
    request(
        app,
        ctx,
        Request {
            track,
            at,
            target,
            linked: None,
        },
    );
}

fn request(app: &mut App, ctx: &Context, request: Request) {
    app.commit_lyric();
    app.editor.track_focus = false;
    crate::ui::lanes::parameter_deactivate(app);
    crate::ui::phonemes::phoneme_deactivate(app);
    ctx.data_mut(|data| data.insert_temp(request_id(), request));
    ctx.send_viewport_cmd(ViewportCommand::RequestPaste);
}

pub(crate) fn clipboard_events(app: &mut App, ctx: &Context) -> bool {
    // Label selections do not focus a TextEdit. Leave their clipboard event
    // for egui's selection plugin instead of copying/cutting editor notes.
    if ctx.plugin::<eframe::egui::text_selection::LabelSelectionState>().lock().has_selection()
        && ctx.input(|input| input.events.iter().any(|event| matches!(event, Event::Copy | Event::Cut)))
    {
        return true;
    }
    if super::paste_options::show(app, ctx) {
        return true;
    }
    let events = ctx.input_mut(|input| {
        let mut commands = Vec::new();
        input.events.retain(|event| {
            if matches!(event, Event::Copy | Event::Cut | Event::Paste(_)) {
                commands.push(event.clone());
                false
            } else {
                true
            }
        });
        commands
    });
    let handled = !events.is_empty();
    if app.editor.track_focus
        || (!app.editor.group_focus && crate::ui::phonemes::phoneme_active(app))
    {
        return handled;
    }
    for event in events {
        match event {
            Event::Copy => super::copy(app, ctx),
            Event::Cut => super::cut(app, ctx),
            Event::Paste(text) => paste_text(app, ctx, &text),
            _ => unreachable!(),
        }
    }
    handled
}

fn paste_text(app: &mut App, ctx: &Context, text: &str) {
    let request = ctx.data_mut(|data| {
        let request = data.get_temp::<Request>(request_id());
        data.remove::<Request>(request_id());
        request
    });
    if !text.starts_with("SVR2CLIP") {
        return;
    }
    let content = match rynthvx::clipboard::read(text) {
        Ok(content) => content,
        Err(error) => {
            app.status = error;
            return;
        }
    };
    if let Some(request) = request {
        app.editor.select_track(request.track);
        if let NotePasteTarget::Group(reference) = request.target {
            app.editor.select_reference(request.track, reference);
        }
        if request.linked.is_none()
            && super::paste_options::queue(app, ctx, text, request.target, Some(request.at))
        {
            return;
        }
        let linked = request.linked.unwrap_or(
            app.preferences.editor.group_paste == crate::ui::settings::GroupPaste::Linked,
        );
        let result = app.paste_content_into(content, request.at, linked, request.target);
        super::report_paste(app, result);
        return;
    }
    let target = app.editor.note_paste_target();
    if !app.editor.group_focus
        && crate::ui::lanes::parameter_active(app)
        && content.parameters.values().any(|curve| !curve.points.is_empty())
    {
        crate::ui::lanes::parameter_paste_text(app, text);
    } else if !content.notes.is_empty() || !content.groups.is_empty() {
        if super::paste_options::queue(app, ctx, text, target, None) {
            return;
        }
        let at = super::paste_position(app, ctx, text);
        let result = app.paste_content(content, at);
        super::report_paste(app, result);
    } else if !app.editor.group_focus && crate::ui::lanes::parameter_active(app) {
        crate::ui::lanes::parameter_paste_text(app, text);
    } else if !app.editor.group_focus && super::anchors(app) {
        crate::ui::piano::anchor_paste_text(app, text);
    } else {
        let at = super::paste_position(app, ctx, text);
        let result = app.paste_content(content, at);
        super::report_paste(app, result);
    }
}
