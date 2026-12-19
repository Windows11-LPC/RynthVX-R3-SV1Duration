use crate::app::App;
use eframe::egui::*;

#[derive(Clone)]
struct Gesture {
    track: u64,
    frame: u64,
}

fn id() -> Id {
    Id::new("track-effects-gesture")
}

pub(super) fn owns(app: &App, ctx: &Context) -> bool {
    ctx.data(|data| data.get_temp::<Gesture>(id()))
        .is_some_and(|gesture| gesture.track == app.editor.track)
}

pub(super) fn begin(app: &mut App, ctx: &Context) {
    if !app.editor.is_editing() {
        app.editor.begin(crate::i18n::t("Effects"));
    }
    let gesture = Gesture {
        track: app.editor.track,
        frame: ctx.cumulative_frame_nr(),
    };
    ctx.data_mut(|data| data.insert_temp(id(), gesture));
}

pub(crate) fn finish_frame(app: &mut App, ctx: &Context) {
    let Some(gesture) = ctx.data(|data| data.get_temp::<Gesture>(id())) else {
        return;
    };
    let cancel = ctx.input(|input| input.key_pressed(Key::Escape));
    if cancel
        || gesture.track != app.editor.track
        || gesture.frame != ctx.cumulative_frame_nr()
        || !ctx.input(|input| input.pointer.primary_down())
    {
        if cancel {
            app.editor.cancel();
            ctx.stop_dragging();
        } else {
            app.editor.finish();
        }
        ctx.data_mut(|data| data.remove::<Gesture>(id()));
    }
}
