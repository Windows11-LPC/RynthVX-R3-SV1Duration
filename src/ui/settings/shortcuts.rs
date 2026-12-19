mod layout;
use crate::{
    app::App,
    ui::shortcuts::{self, Binding},
};
use eframe::egui::*;

#[derive(Clone, Default)]
struct State {
    search: String,
    capture: Option<String>,
    error: Option<String>,
    last_frame: u64,
}

pub(super) fn show(app: &mut App, ui: &mut Ui) {
    let id = ui.make_persistent_id("shortcut-settings");
    let mut state = ui
        .ctx()
        .data(|data| data.get_temp::<State>(id))
        .unwrap_or_default();
    let frame = ui.ctx().cumulative_frame_nr();
    if state.last_frame + 1 < frame {
        state.capture = None;
    }
    state.last_frame = frame;
    layout::style(ui);
    if layout::header(ui, &mut state.search) {
        app.preferences.shortcuts = Default::default();
        state.capture = None;
        state.error = None;
    }
    capture(app, ui, &mut state);
    if let Some(error) = &state.error {
        ui.colored_label(Color32::LIGHT_RED, error);
    }
    let query = state.search.to_lowercase();
    let mut category = "";
    let mut shown = false;
    for shortcut in shortcuts::ALL {
        let binding = app.preferences.shortcuts.binding(shortcut);
        let label = binding.map_or_else(|| crate::i18n::t("Unassigned").into(), Binding::label);
        let name = crate::i18n::t(shortcut.label);
        let group = crate::i18n::t(shortcut.category);
        if !query.is_empty()
            && !format!("{group} {name} {label}")
                .to_lowercase()
                .contains(&query)
        {
            continue;
        }
        shown = true;
        if category != shortcut.category {
            layout::section(ui, group, category.is_empty());
            category = shortcut.category;
        }
        let capturing = state.capture.as_deref() == Some(shortcut.id);
        let held = ui.input(|input| input.modifiers);
        let button_label = if !capturing {
            label
        } else if held.any() {
            Binding::modifier_label(held)
        } else {
            crate::i18n::t("Press a Shortcut…").into()
        };
        if layout::row(ui, name, &button_label, true)
            .on_hover_text(crate::i18n::t(
                "Click to record a shortcut. Press Backspace to clear it or Escape to cancel.",
            ))
            .clicked()
        {
            state.capture = Some(shortcut.id.into());
            state.error = None;
        }
    }
    let fixed = [
        ("Copy / Cut / Paste", "Ctrl+C / Ctrl+X / Ctrl+V"),
        ("Cancel / Unselect", "Esc"),
        ("Create Notes / Edit Lyrics", "Double Click"),
        ("Pan View", "Drag (middle button)"),
    ];
    let mut heading = false;
    for (name, keys) in fixed {
        let name = crate::i18n::t(name);
        let keys = crate::ui::chrome::shortcut_text(keys);
        if !query.is_empty() && !format!("{name} {keys}").to_lowercase().contains(&query) {
            continue;
        }
        shown = true;
        if !heading {
            layout::section(ui, crate::i18n::t("System Shortcuts and Gestures"), category.is_empty());
            heading = true;
        }
        layout::row(ui, name, &keys, false);
    }
    if !shown {
        ui.weak(crate::i18n::t("No Matching Shortcuts"));
    }
    ui.ctx().data_mut(|data| data.insert_temp(id, state));
}

fn capture(app: &mut App, ui: &Ui, state: &mut State) {
    let Some(shortcut) = state
        .capture
        .as_ref()
        .and_then(|id| shortcuts::ALL.iter().find(|shortcut| shortcut.id == id))
    else {
        return;
    };
    let pressed = ui.input_mut(|input| {
        let key = input.events.iter().find_map(|event| match event {
            Event::Key {
                key,
                modifiers,
                pressed: true,
                repeat: false,
                ..
            } if !Binding::is_modifier(*key) => Some((*key, *modifiers)),
            _ => None,
        });
        if key.is_some() {
            input
                .events
                .retain(|event| !matches!(event, Event::Key { .. } | Event::Text(_)));
        }
        key
    });
    if let Some((key, modifiers)) = pressed {
        if key == Key::Escape {
            state.capture = None;
            return;
        }
        if matches!(key, Key::C | Key::X | Key::V) && modifiers.command {
            state.error = Some(
                crate::i18n::t("Copy, Cut and Paste use the system clipboard shortcuts.").into(),
            );
            return;
        }
        let binding = (key != Key::Backspace).then(|| Binding::capture(key, modifiers));
        if let Some(conflict) =
            binding.and_then(|binding| app.preferences.shortcuts.conflict(shortcut.id, binding))
        {
            state.error = Some(crate::lformat!(
                "This shortcut is already assigned to {}.",
                crate::i18n::t(conflict.label)
            ));
            return;
        }
        app.preferences.shortcuts.set(shortcut, binding);
        state.capture = None;
        state.error = None;
    }
}
