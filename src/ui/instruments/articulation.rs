use crate::{
    app::App,
    model::{EntityId, Note},
    ui::theme::*,
};
use eframe::egui::*;
use std::collections::{BTreeMap, HashSet};

mod dock;
mod grid;
mod panel;
mod rules;
pub use dock::toolbar;
pub(super) use panel::show as panels;
use rules::{GROUPS, Group, TOGGLES};

fn label(name: &'static str) -> &'static str {
    super::native_label(match name {
        "Staccato" => "Articulation_Staccato",
        "Tenuto" => "Articulation_Tenuto",
        "Accent" => "Articulation_Accent",
        "Slur" => "Articulation_Slur",
        "Portamento" => "Articulation_Portamento",
        "Tremolo" => "Articulation_Tremolo",
        "Breath" => "Articulation_Breath",
        "Harmonics" => "Articulation_Harmonics",
        "Scoop" => "Articulation_Scoop",
        "Doit" => "Articulation_Doit",
        "Fall" => "Articulation_Fall",
        "Stopped" => "Articulation_Stopped",
        "Trill" => "Articulation_Trill",
        "Arco" => "Articulation_Arco",
        "C. Legno" => "Articulation_C. Legno",
        "Pizz." => "Articulation_Pizz.",
        "Fingerb." => "Articulation_Fingerb.",
        "Center" => "Articulation_Center",
        "Bridge" => "Articulation_Bridge",
        "Open" => "Articulation_Open",
        "Straight" => "Articulation_Straight",
        "Cup" => "Articulation_Cup",
        "Stem" => "Articulation_Stem",
        "Senza Sordino" => "Articulation_Senza Sordino",
        "Con Sordino" => "Articulation_Con Sordino",
        _ => unreachable!("articulation without a label: {name}"),
    })
}

fn names(note: &Note) -> Vec<String> {
    note.attributes
        .get("articulations")
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(str::to_owned))
        .collect()
}
fn write(note: &mut Note, names: Vec<String>) {
    note.attributes
        .insert("articulations".into(), serde_json::json!(names));
    note.attributes
        .insert("articulationsFixed".into(), true.into());
}
/// Effective articulations of every note in the edited group.
fn current(app: &App) -> BTreeMap<EntityId, Vec<String>> {
    app.editor
        .notes()
        .iter()
        .map(|n| {
            (
                n.id,
                super::smart::articulations(app, app.editor.reference.unwrap_or(0), n),
            )
        })
        .collect()
}
fn creating_note_id(app: &App) -> Option<EntityId> {
    match app.gesture {
        Some(crate::ui::piano::Gesture::Create { id, .. }) => Some(id),
        _ => None,
    }
}
fn is_target_note(app: &App, id: EntityId) -> bool {
    app.editor.selected.contains(&id) || creating_note_id(app) == Some(id)
}
fn selected(app: &App) -> Vec<Vec<String>> {
    app.editor
        .notes()
        .iter()
        .filter(|n| is_target_note(app, n.id))
        .map(|n| super::smart::articulations(app, app.editor.reference.unwrap_or(0), n))
        .collect()
}
fn active(app: &App) -> HashSet<String> {
    selected(app).into_iter().flatten().collect()
}
/// Articulation names the current track's instrument model accepts.
fn supported(app: &App) -> HashSet<String> {
    super::current(app)
        .map(|entry| entry.articulations.supported().into_iter().collect())
        .unwrap_or_default()
}
fn can_edit(app: &App) -> bool {
    let creating = creating_note_id(app).is_some();
    (!app.editor.is_editing() || creating) && (!app.editor.selected.is_empty() || creating)
}
fn edit_targets(app: &mut App, label: &str, mut change: impl FnMut(&mut Note)) {
    if let Some(id) = creating_note_id(app) {
        if let Some(note) = app
            .editor
            .group_mut()
            .and_then(|group| group.notes.iter_mut().find(|note| note.id == id))
        {
            change(note);
        }
    } else if !app.editor.is_editing() && !app.editor.selected.is_empty() {
        app.editor.begin(label);
        let selected = app.editor.selected.clone();
        if let Some(group) = app.editor.group_mut() {
            for note in &mut group.notes {
                if selected.contains(&note.id) {
                    change(note);
                }
            }
        }
        app.editor.finish();
    }
}
fn contains(names: &[String], name: &'static str) -> bool {
    rules::stored(name)
        .iter()
        .any(|stored| names.iter().any(|v| v == stored))
}
fn chosen(app: &App, name: &'static str) -> bool {
    let notes = selected(app);
    !notes.is_empty() && notes.iter().all(|names| contains(names, name))
}
fn shown(supported: &HashSet<String>, name: &'static str) -> bool {
    rules::stored(name).iter().any(|n| supported.contains(*n))
}
fn connected(app: &App) -> Vec<EntityId> {
    let notes = app.editor.notes();
    let reference = app.editor.active_ref().unwrap_or(&app.editor.current_track().main_ref);
    let offset = reference.blick_offset;
    let transpose = crate::synthesis::instruments::tuning_transposition(reference).unwrap_or(0.0);
    let eligible: Vec<_> = notes.iter().enumerate().filter(|(_, note)| {
        !note.muted() && note.duration > 0 && note.onset.checked_add(note.duration).is_some()
    }).map(|(index, _)| index).collect();
    let rows: Vec<_> = eligible
        .iter()
        .map(|&index| {
            let note = &notes[index];
            crate::synthesis::instruments::VoiceNote {
                start: app.editor.project.time.seconds_at(note.onset.saturating_add(offset)),
                end: app.editor.project.time.seconds_at(note.onset.saturating_add(note.duration).saturating_add(offset)),
                pitch: f64::from(note.pitch + reference.pitch_offset)
                    + note.extra.get("detune").and_then(serde_json::Value::as_f64).unwrap_or(0.0) / 100.0
                    + transpose,
            }
        })
        .collect();
    crate::synthesis::instruments::connected_pairs(&rows)
        .into_iter()
        .map(|(left, _)| notes[eligible[left]].id)
        .collect()
}

fn enabled(app: &App, name: &'static str) -> bool {
    if !can_edit(app) {
        return false;
    }
    let blocked = rules::blocked(&active(app));
    if rules::stored(name).iter().all(|n| blocked.contains(n)) {
        return false;
    }
    name != "Slur"
        || connected(app)
            .iter()
            .any(|id| is_target_note(app, *id))
}
fn toggle(app: &mut App, name: &'static str) {
    let remove = chosen(app, name);
    let current = current(app);
    let connected = connected(app);
    let stored = rules::stored(name);
    edit_targets(app, crate::i18n::t("Articulation"), |n| {
        if name == "Slur" && !connected.contains(&n.id) {
            return;
        }
        let mut next = current.get(&n.id).cloned().unwrap_or_else(|| names(n));
        next.retain(|v| !stored.contains(&v.as_str()));
        if !remove {
            for (from, implied) in rules::IMPLIES {
                if name == from && !next.iter().any(|v| v == implied) {
                    next.push(implied.into());
                }
            }
            next.push(if name == "Trill" { "Trill Minor" } else { name }.into());
        }
        write(n, next);
    });
}

/// Dropdown items offered for the current instrument: the default plus every supported item.
fn items(group: &Group, supported: &HashSet<String>) -> Vec<(&'static str, &'static str)> {
    group
        .items
        .iter()
        .copied()
        .filter(|(n, _)| *n == group.default || supported.contains(*n))
        .collect()
}
fn visible_groups(app: &App) -> Vec<&'static Group> {
    let supported = supported(app);
    GROUPS
        .iter()
        .filter(|g| items(g, &supported).len() >= 2)
        .collect()
}
/// The selected notes' common item of a group, or None when they differ.
fn value(app: &App, group: &Group) -> Option<&'static str> {
    let mut values = selected(app).into_iter().map(|names| {
        group
            .items
            .iter()
            .find(|(n, _)| names.iter().any(|v| v == n))
            .map_or(group.default, |i| i.0)
    });
    let first = values.next().unwrap_or(group.default);
    values.all(|v| v == first).then_some(first)
}
fn choose(app: &mut App, group: &'static Group, item: &'static str) {
    let current = current(app);
    edit_targets(app, crate::i18n::t("Articulation"), |n| {
        let mut next = current.get(&n.id).cloned().unwrap_or_else(|| names(n));
        next.retain(|v| !group.items.iter().any(|(i, _)| i == v));
        if item != group.default {
            next.push(item.into());
        }
        write(n, next);
    });
}
fn technique(app: &mut App, ui: &mut Ui, group: &'static Group, width: f32) -> Response {
    let options = items(group, &supported(app));
    let mut others = active(app);
    others.retain(|v| !group.items.iter().any(|(i, _)| i == v));
    let blocked = rules::blocked(&others);
    let current = value(app, group);
    let mut picked = None;
    let response = ui
        .add_enabled_ui(can_edit(app), |ui| {
            crate::ui::theme::dropdown(("instrument-technique", group.default))
                .width(width)
                .selected_text(current.map_or_else(|| crate::i18n::t("(multiple values)"), label))
                .show_ui(ui, |ui| {
                    for (name, description) in options {
                        let mut response = ui.add_enabled(
                            !blocked.contains(name),
                            Button::selectable(current == Some(name), label(name)),
                        );
                        if !description.is_empty() {
                            response = response.on_hover_text(crate::i18n::t(description));
                        }
                        if response.clicked() {
                            picked = Some(name);
                        }
                    }
                });
        })
        .response
        .on_hover_text(super::native_label(group.label));
    if let Some(item) = picked
        && current != Some(item)
    {
        choose(app, group, item);
    }
    response
}

fn trill_supported(app: &App) -> bool {
    shown(&supported(app), "Trill")
}
fn interval(app: &mut App, ui: &mut Ui) {
    let mut major = chosen(app, "Trill")
        && selected(app)
            .iter()
            .all(|names| names.iter().any(|v| v == "Trill Major"));
    let initial = major;
    ui.add_enabled_ui(chosen(app, "Trill") && !app.editor.is_editing(), |ui| {
        crate::ui::theme::dropdown("instrument-trill-interval")
            .width(72.0)
            .selected_text(super::native_label(if major {
                "Articulation_major"
            } else {
                "Articulation_minor"
            }))
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut major, false, super::native_label("Articulation_minor"));
                ui.selectable_value(&mut major, true, super::native_label("Articulation_major"));
            });
    });
    if initial != major {
        let current = current(app);
        edit_targets(app, crate::i18n::t("Articulation"), |n| {
            let mut values = current.get(&n.id).cloned().unwrap_or_else(|| names(n));
            for name in &mut values {
                if name.starts_with("Trill ") {
                    *name = if major { "Trill Major" } else { "Trill Minor" }.into();
                }
            }
            write(n, values);
        });
    }
}

pub(super) fn clear(app: &mut App) {
    if !can_edit(app) {
        return;
    }
    edit_targets(app, crate::i18n::t("Articulation"), |n| {
        n.attributes.remove("articulations");
        n.attributes.insert("articulationsFixed".into(), true.into());
    });
}

fn cycle_trill_interval(app: &mut App) {
    if !can_edit(app) || !chosen(app, "Trill") {
        return;
    }
    let major = !selected(app)
        .iter()
        .all(|names| names.iter().any(|v| v == "Trill Major"));
    let current = current(app);
    edit_targets(app, crate::i18n::t("Articulation"), |n| {
        let mut values = current.get(&n.id).cloned().unwrap_or_else(|| names(n));
        for name in &mut values {
            if name.starts_with("Trill ") {
                *name = if major { "Trill Major" } else { "Trill Minor" }.into();
            }
        }
        write(n, values);
    });
}

const SHORTCUT_TOGGLES: [(&str, &str); 13] = [
    ("art-toggle-staccato", "Staccato"),
    ("art-toggle-tenuto", "Tenuto"),
    ("art-toggle-accent", "Accent"),
    ("art-toggle-slur", "Slur"),
    ("art-toggle-portamento", "Portamento"),
    ("art-toggle-tremolo", "Tremolo"),
    ("art-toggle-breath", "Breath"),
    ("art-toggle-harmonics", "Harmonics"),
    ("art-toggle-scoop", "Scoop"),
    ("art-toggle-doit", "Doit"),
    ("art-toggle-fall", "Fall"),
    ("art-toggle-stopped", "Stopped"),
    ("art-trill", "Trill"),
];

const SHORTCUT_TECHNIQUES: [(&str, usize, &str); 12] = [
    ("art-tech-arco", 0, "Arco"),
    ("art-tech-c-legno", 0, "C. Legno"),
    ("art-tech-pizz", 0, "Pizz."),
    ("art-tech-fingerb", 1, "Fingerb."),
    ("art-tech-center", 1, "Center"),
    ("art-tech-bridge", 1, "Bridge"),
    ("art-tech-open", 2, "Open"),
    ("art-tech-straight", 2, "Straight"),
    ("art-tech-cup", 2, "Cup"),
    ("art-tech-stem", 2, "Stem"),
    ("art-tech-senza-sordino", 3, "Senza Sordino"),
    ("art-tech-con-sordino", 3, "Con Sordino"),
];

pub fn shortcuts(app: &mut App, ctx: &Context) -> bool {
    if !app.editor.current_track().is_instrument() {
        return false;
    }
    if app.recording.active() {
        return ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::R));
    }
    if !can_edit(app) {
        return false;
    }
    let bindings = app.preferences.shortcuts.clone();
    let supported = supported(app);
    if bindings.consume_id(ctx, "art-clear") {
        clear(app);
        return true;
    }
    if bindings.consume_id(ctx, "art-smart") {
        super::smart::toggle(app);
        return true;
    }
    if trill_supported(app) && bindings.consume_id(ctx, "art-trill-interval") {
        cycle_trill_interval(app);
        return true;
    }
    for (id, name) in SHORTCUT_TOGGLES {
        let trill_default = id == "art-trill"
            && crate::ui::shortcuts::ALL
                .iter()
                .find(|s| s.id == id)
                .is_some_and(|s| bindings.binding(s).is_none())
            && ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::R));
        if shown(&supported, name)
            && enabled(app, name)
            && (bindings.consume_id(ctx, id) || trill_default)
        {
            toggle(app, name);
            return true;
        }
    }
    for (id, group_idx, item) in SHORTCUT_TECHNIQUES {
        let group = &GROUPS[group_idx];
        let available = (item == group.default && items(group, &supported).len() >= 2)
            || supported.contains(item);
        if available && bindings.consume_id(ctx, id) {
            let mut others = active(app);
            others.retain(|v| !group.items.iter().any(|(i, _)| i == v));
            if !rules::blocked(&others).contains(item) && value(app, group) != Some(item) {
                choose(app, group, item);
            }
            return true;
        }
    }
    false
}

pub fn menu(app: &mut App, ui: &mut Ui) {
    let bindings = app.preferences.shortcuts.clone();
    let instrument = app.editor.current_track().is_instrument();
    let supported = if instrument { supported(app) } else { HashSet::new() };
    let smart_enabled = instrument && super::smart::can_toggle(app);
    let smart_active = instrument && super::smart::chosen(app);
    let menu_btn = |ui: &mut Ui, text: &str, id: &str, is_enabled: bool, is_selected: bool| {
        let label = bindings.id_label(id);
        let mut button = Button::new(text).min_size(vec2(190.0, 22.0)).selected(is_selected);
        if !label.is_empty() {
            button = button.shortcut_text(label);
        }
        let resp = ui.add_enabled(is_enabled, button);
        if resp.clicked() {
            ui.close();
            true
        } else {
            false
        }
    };
    if menu_btn(
        ui,
        crate::i18n::t("Clear Articulations"),
        "art-clear",
        instrument && can_edit(app),
        false,
    ) {
        clear(app);
    }
    if menu_btn(
        ui,
        crate::i18n::t("Smart Articulations"),
        "art-smart",
        smart_enabled,
        smart_active,
    ) {
        super::smart::toggle(app);
    }
    if instrument && !supported.is_empty() {
        let toggles: Vec<_> = TOGGLES
            .into_iter()
            .filter(|(name, ..)| shown(&supported, name))
            .collect();
        if !toggles.is_empty() {
            ui.separator();
            for (name, _, _) in toggles {
                let id = SHORTCUT_TOGGLES
                    .iter()
                    .find(|&&(_, n)| n == name)
                    .map_or("", |&(id, _)| id);
                if menu_btn(ui, label(name), id, enabled(app, name), chosen(app, name)) {
                    toggle(app, name);
                }
            }
        }
        let groups = visible_groups(app);
        if !groups.is_empty() {
            ui.separator();
            for group in groups {
                ui.menu_button(super::native_label(group.label), |ui| {
                    let current_val = value(app, group);
                    let mut others = active(app);
                    others.retain(|v| !group.items.iter().any(|(i, _)| i == v));
                    let blocked = rules::blocked(&others);
                    for (item_name, _) in items(group, &supported) {
                        let id = SHORTCUT_TECHNIQUES
                            .iter()
                            .find(|&&(_, _, n)| n == item_name)
                            .map_or("", |&(id, _, _)| id);
                        if menu_btn(
                            ui,
                            label(item_name),
                            id,
                            can_edit(app) && !blocked.contains(item_name),
                            current_val == Some(item_name),
                        ) && current_val != Some(item_name)
                        {
                            choose(app, group, item_name);
                        }
                    }
                });
            }
        }
    }
}

pub fn note_symbols(
    ui: &Ui,
    names: &[String],
    rect: Rect,
    clip: Rect,
    start_x: f32,
    color: Color32,
) {
    let mut x = start_x;
    for (name, icon, _) in TOGGLES {
        if name == "Slur" {
            continue;
        }
        if name == "Staccato" && contains(names, name) {
            let radius = (rect.height() * 0.18).clamp(1.25, 5.0);
            let center = pos2(x + radius + 2.0, rect.center().y);
            if center.x + radius <= rect.right() {
                ui.painter()
                    .with_clip_rect(rect.intersect(clip))
                    .circle_filled(center, radius, color);
                x += radius * 2.0 + 6.0;
            }
            continue;
        }
        if contains(names, name) && x + 14.0 < rect.right() {
            let icon_rect =
                Rect::from_center_size(pos2(x + 7.0, rect.center().y), vec2(14.0, 14.0));
            if clip.contains_rect(icon_rect) {
                icon.paint(ui, icon_rect, color);
            }
            x += 16.0;
        }
    }
}
