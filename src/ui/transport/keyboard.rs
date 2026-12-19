use crate::app::App;
use eframe::egui::{Context, Event, Key, Modifiers};

#[derive(Clone, Copy)]
enum Action {
    Toggle,
    Stop,
    End,
    ToggleLoop,
    ToggleMetronome,
    Record,
}

fn action(bindings: &crate::ui::shortcuts::Shortcuts, key: Key, modifiers: Modifiers) -> Option<Action> {
    [
        (Key::Space, Modifiers::COMMAND, Action::Stop),
        (Key::Space, Modifiers::NONE, Action::Toggle),
        (Key::End, Modifiers::COMMAND, Action::End),
        (Key::L, Modifiers::ALT, Action::ToggleLoop),
        (Key::M, Modifiers::ALT, Action::ToggleMetronome),
        (Key::R, Modifiers::NONE, Action::Record),
    ].into_iter().find(|(default_key, default_modifiers, _)| bindings.matches(*default_key, *default_modifiers, key, modifiers))
        .map(|(_, _, action)| action)
}

pub fn shortcuts(app: &mut App, ctx: &Context) {
    if app.settings || !ctx.input(|input| input.focused)
        || app.recording.has_dialog()
        || ctx.text_edit_focused() || app.lyric.is_some() || app.rocoflex.text_edit_focused(ctx)
    {
        return;
    }
    let is_instrument = app.editor.current_track().is_instrument();
    let actions = ctx.input_mut(|input| {
        let mut actions = Vec::new();
        let mut space = false;
        input.events.retain(|event| {
            if is_instrument && matches!(event, Event::Text(text) if text == "*") {
                actions.push(Action::Record);
                return false;
            }
            if let Event::Key { key, modifiers, pressed, repeat, .. } = event
                && let Some(action) = action(&app.preferences.shortcuts, *key, *modifiers)
            {
                if matches!(action, Action::Record)
                    && is_instrument
                    && *key == Key::R
                    && *modifiers == Modifiers::NONE
                {
                    return true;
                }
                space |= *key == Key::Space;
                if *pressed && !*repeat {
                    actions.push(action);
                }
                return false;
            }
            true
        });
        if space {
            input.events.retain(|event| !matches!(event, Event::Text(text) if text == " "));
        }
        actions
    });
    for action in actions {
        match action {
            Action::Toggle => {
                app.stop_midi_recording(true);
                if !app.plugin_requests_host_play_toggle() {
                    app.editor.transport.toggle();
                }
            }
            Action::Stop => {
                app.stop_midi_recording(true);
                if app.is_host_transport_linked() {
                    app.host.push_command(crate::plugin::HostCommand::RequestHostPlayback(false));
                }
                app.editor.transport.stop();
            }
            Action::Record => {
                if !app.settings && !app.about && !app.voice_manager && !app.instrument_manager
                    && app.pending.is_none() && app.error.is_none() && !eframe::egui::Popup::is_any_open(ctx)
                {
                    app.toggle_midi_recording();
                }
            }
            Action::End => {
                let end_pos = app.editor.project.end();
                app.editor.transport.position = end_pos;
                let secs = app.editor.project.time.seconds_at(end_pos);
                app.plugin_seek_to(secs);
            }
            Action::ToggleLoop => {
                app.editor.transport.looping = !app.editor.transport.looping;
                app.preferences.looping = app.editor.transport.looping;
                app.plugin_set_loop(app.editor.transport.looping);
            }
            Action::ToggleMetronome => {
                let next = !app.synthesis.metronome_enabled();
                app.synthesis.set_metronome(next);
                app.preferences.metronome = next;
            }
        }
    }
}
