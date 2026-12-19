//! Contextual callouts appear on a relevant event, independently of hover hints,
//! gated by user preference and featuring a dismissal checkbox.
mod callout;

use crate::{app::App, synthesis::voice::VoiceFamily, ui::state::Column};
use eframe::egui::*;

#[derive(Clone, Default)]
struct State {
    failed: bool,
    open: bool,
    r2_open: bool,
}

impl State {
    fn update(&mut self, failed: bool, enabled: bool) {
        if !enabled {
            self.failed = false;
            self.open = false;
            return;
        }
        if failed && !self.failed {
            self.open = true;
        } else if !failed {
            self.open = false;
        }
        self.failed = failed;
    }
}

pub(crate) fn show(app: &mut App, ctx: &Context) {
    let id = Id::new(("contextual-render-failure", app.editor.instance));
    let mut state = ctx
        .data(|data| data.get_temp::<State>(id))
        .unwrap_or_default();
    let failed = app.synthesis.failure_status().is_some()
        || app
            .synthesis
            .export_result
            .as_ref()
            .is_some_and(Result::is_err);
    state.update(
        failed,
        app.preferences.contextual_tooltips && !app.preferences.render_failure_tip_suppressed,
    );
    if !app.preferences.contextual_tooltips {
        state.r2_open = false;
    } else if !app.preferences.r2_compatibility_tip_seen {
        state.r2_open |= app.synthesis.loaded_voice_keys().any(|key| {
            app.synthesis.library.entry(key).is_some_and(|entry| {
                !entry.database_id.starts_with("flat:")
                    && matches!(
                        entry.family,
                        Some(VoiceFamily::Sv1 | VoiceFamily::Sv2Compatible | VoiceFamily::R2Std)
                    )
            })
        });
    }
    if app.view.columns.contains(&Column::Render) && !app.view.auto_hidden.contains(&Column::Render)
    {
        state.open = false;
    }
    let blocked = app.settings
        || app.about
        || app.pending.is_some()
        || app.error.is_some()
        || app.voice_manager
        || app.instrument_manager
        || app.first_run.is_some()
        || app.recording.has_dialog()
        || app.rename.is_some()
        || app.modify_dialog.is_some()
        || app.midi_import.is_some()
        || app.synthesis.context_import.dialog.is_some()
        || app.editor.is_editing()
        || Popup::is_any_open(ctx)
        || ctx.memory(|memory| memory.top_modal_layer().is_some())
        || !ctx.input(|input| input.focused);
    if state.open && !blocked {
        callout::show(
            app,
            ctx,
            id.with("render"),
            Tip::RenderFailure,
            &mut state.open,
        );
    } else if state.r2_open && !blocked {
        callout::show(
            app,
            ctx,
            id.with("r2"),
            Tip::R2Compatibility,
            &mut state.r2_open,
        );
        app.preferences.r2_compatibility_tip_seen = true;
    }
    ctx.data_mut(|data| data.insert_temp(id, state));
}

#[derive(Clone, Copy)]
enum Tip {
    RenderFailure,
    R2Compatibility,
}

impl Tip {
    fn title(self) -> &'static str {
        match self {
            Self::RenderFailure => "Rendering failed",
            Self::R2Compatibility => "R2 voice compatibility",
        }
    }

    fn body(self) -> &'static str {
        match self {
            Self::RenderFailure => "Check the Render tab to see what went wrong.",
            Self::R2Compatibility => {
                "Repackaged R2 banks use SV2 compatibility mode and the Sing/Rap controls. For legacy synthesis and Manual mode, load an original legacy R2 bank. Legacy R2 AI versions are marked SV1 in the Voice panel."
            }
        }
    }
}
