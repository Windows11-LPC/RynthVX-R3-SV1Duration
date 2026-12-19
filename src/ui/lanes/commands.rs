use rynthvx::clipboard::{self,Content};
use super::{active_lane, editable_bounds, reconcile};
use crate::{app::App, model::QUARTER};
use eframe::egui::{Context, ViewportCommand};
use std::collections::{BTreeMap, BTreeSet};

pub fn parameter_keyboard(app: &mut App, ctx: &Context) -> bool {
    if parameter_active(app) && !capability_allowed(app) {
        use eframe::egui::{Key,Modifiers};
        for key in [Key::ArrowLeft,Key::ArrowRight,Key::ArrowDown,Key::ArrowUp] {
            app.preferences.shortcuts.consume(ctx, key, Modifiers::NONE);
        }
        return true;
    }
    if !parameter_has_selection(app) || app.gesture.is_some() || app.editor.is_editing() {
        return false;
    }
    use eframe::egui::{Key, Modifiers};
    let target = &app.parameter_lane.owner.as_ref().unwrap().target;
    let (low, high) = super::accepted_parameter_range(app,target);
    for (key, time, value) in [
        (Key::ArrowLeft, -crate::model::ticks(app.view.step()), 0.0),
        (Key::ArrowRight, crate::model::ticks(app.view.step()), 0.0),
        (Key::ArrowDown, 0, -(high - low) * 0.01),
        (Key::ArrowUp, 0, (high - low) * 0.01),
    ] {
        if app.preferences.shortcuts.consume(ctx, key, Modifiers::NONE) {
            shift_selected(app, time, value);
            return true;
        }
    }
    false
}

pub fn parameter_active(app: &App) -> bool {
    let Some(owner) = &app.parameter_lane.owner else {
        return false;
    };
    !app.piano_collapsed
        && app.parameter_lane.focused
        && app.editor.track == owner.track
        && app.editor.reference == Some(owner.reference)
        && app
            .editor
            .active_ref()
            .is_some_and(|reference| reference.group_id == owner.group)
        && active_lane(app).is_some_and(|lane| lane.visible && lane.foreground == owner.target)
}

pub fn parameter_has_selection(app: &App) -> bool {
    parameter_active(app) && capability_allowed(app) && !selected(app).is_empty()
}

pub fn parameter_can_paste(app: &App) -> bool {
    clipboard::can_paste() && parameter_active(app)
        && editable(app)
        && app.editor.group().is_some()
        && !app.editor.is_editing()
        && app.gesture.is_none()
}

pub fn parameter_deactivate(app: &mut App) {
    if matches!(
        app.gesture,
        Some(crate::ui::piano::Gesture::Parameter { .. })
    ) {
        super::selection::finish_drag(app, false);
    }
    app.parameter_lane.focused = false;
}

pub fn parameter_clear(app: &mut App) {
    app.parameter_lane.selected.clear();
    app.parameter_lane.others.clear();
    app.parameter_lane.anchor = None;
}

pub fn parameter_select_all(app: &mut App) {
    if !ready(app) {
        return;
    }
    let Some((begin, end)) = editable_bounds(app) else {
        return;
    };
    let target = &app.parameter_lane.owner.as_ref().unwrap().target;
    app.parameter_lane.selected = app
        .editor
        .automation(target)
        .into_iter()
        .flat_map(|curve| &curve.points)
        .filter_map(|&(time, _)| (begin..=end).contains(&time).then_some(time))
        .collect();
    app.parameter_lane.anchor = app.parameter_lane.selected.first().copied();
}

pub fn parameter_copy(app: &mut App, ctx: &Context) {
    if !ready(app) {
        return;
    }
    match clipboard_text(app) {
        Ok(Some((text, count))) => {
            ctx.copy_text(text);
            app.status = format!("Copied {count} parameter points");
        }
        Ok(None) => {}
        Err(error) => app.error = Some(error),
    }
}

pub fn parameter_cut(app: &mut App, ctx: &Context) {
    if !ready(app) {
        return;
    }
    let points = selected(app);
    if points.is_empty() {
        return;
    }
    match clipboard_text(app) {
        Ok(Some((text, count))) => {
            ctx.copy_text(text);
            if remove(app, &points, "Cut parameter points") {
                parameter_clear(app);
                app.status = format!("Cut {count} parameter points");
            }
        }
        Ok(None) => {}
        Err(error) => app.error = Some(error),
    }
}

pub fn parameter_delete(app: &mut App) {
    if !ready(app) {
        return;
    }
    let points = selected(app);
    if !points.is_empty() && remove(app, &points, "Delete parameter points") {
        parameter_clear(app);
    }
}

pub fn parameter_paste(app: &mut App, ctx: &Context) {
    if ready(app) && parameter_can_paste(app) {
        ctx.send_viewport_cmd(ViewportCommand::RequestPaste);
    }
}

pub fn parameter_paste_text(app: &mut App, text: &str) {
    if !ready(app) || !parameter_can_paste(app) {
        return;
    }
    let mut data = match clipboard::read(text) {
        Ok(data) => data,
        Err(error) => {
            app.error = Some(error);
            return;
        }
    };
    if app.synthesis.library.settings.experiments.enabled
        && app.preferences.lane_note_automation_paste
        && !data.notes.is_empty()
        && data.groups.is_empty()
    {
        let target = app.parameter_lane.owner.as_ref().unwrap().target.clone();
        let Some(origin) = data.origin() else {
            return;
        };
        let key = target.key().to_owned();
        let Some(curve) = data
            .parameters
            .remove(&key)
            .filter(|curve| !curve.points.is_empty())
        else {
            return;
        };
        let at = app.editor.transport.position;
        let Some(reference) = app.editor.active_ref() else {
            return;
        };
        let delta = i128::from(at) - i128::from(reference.blick_offset) - i128::from(origin);
        let Some((minimum, maximum)) = editable_bounds(app) else {
            return;
        };
        let mut pasted = Vec::with_capacity(curve.points.len());
        for (time, value) in curve.points {
            let Ok(shifted) = i64::try_from(i128::from(time) + delta) else {
                app.error = Some(crate::i18n::t("Paste position is out of range.").into());
                return;
            };
            if (minimum..=maximum).contains(&shifted) {
                pasted.push((shifted, value));
            }
        }
        if pasted.is_empty() {
            return;
        }
        let (low, high) = super::accepted_parameter_range(app, &target);
        if super::standard_expression_limit(app, &target).is_some() {
            for (_, value) in &mut pasted {
                *value = value.clamp(low, high);
            }
        }
        let mut replacement: BTreeMap<_, _> = app
            .editor
            .automation(&target)
            .into_iter()
            .flat_map(|curve| curve.points.iter().copied())
            .collect();
        let count = pasted.len();
        let times = pasted.iter().map(|point| point.0).collect();
        replacement.extend(pasted);
        if replace(
            app,
            replacement.into_iter().collect(),
            crate::i18n::t("Paste Parameter Control Points"),
        ) {
            app.parameter_lane.selected = times;
            app.parameter_lane.anchor = app.parameter_lane.selected.first().copied();
            app.status = format!("Pasted {count} parameter points");
        }
        return;
    }
    let from_synced_notes = !data.notes.is_empty() || !data.groups.is_empty();
    if from_synced_notes {
        if data.parameters.values().all(|curve| curve.points.is_empty()) {
            let at = app.editor.transport.position;
            if let Err(error) = app.paste_content(data, at) {
                app.error = Some(error);
            }
            return;
        }
        data.notes.clear();
        data.groups.clear();
        data.library.clear();
        data.tracks.clear();
        data.pitch_controls.clear();
    }
    for parameter in crate::model::Parameter::ALL {
        if data.parameters.contains_key(parameter.key())
            && let Some(reason)=super::parameter_unavailable(app,&parameter) {
            if from_synced_notes {
                data.parameters.remove(parameter.key());
                continue;
            }
            app.status=crate::i18n::t(reason).into();
            return;
        }
        if super::standard_expression_limit(app,&parameter).is_some()
            && let Some(curve)=data.parameters.get_mut(parameter.key()) {
            let (low,high)=super::accepted_parameter_range(app,&parameter);
            for (_,value) in &mut curve.points {*value=(*value).clamp(low,high);}
        }
    }
    if data.parameters.values().all(|curve| curve.points.is_empty()) {
        app.status = crate::i18n::t("No compatible parameters to paste").into();
        return;
    }
    let at=app.editor.transport.position;
    if let Err(error)=app.paste_content(data,at){app.error=Some(error);}
}

pub fn parameter_duplicate(app: &mut App) {
    if !ready(app) || !editable(app) {
        return;
    }
    let points = selected(app);
    let Some(&(last, _)) = points.last() else {
        return;
    };
    let Some(at) = last.checked_add(QUARTER) else {
        app.status = "The duplicate position exceeds the parameter time range.".into();
        return;
    };
    insert(app, points, at, "Duplicate parameter points");
}

pub(super) fn shift_selected(app: &mut App, delta_time: i64, delta_value: f64) {
    if !ready(app) || !editable(app) || !delta_value.is_finite() {
        return;
    }
    let points = selected(app);
    let (Some(&(first, _)), Some(&(last, _)), Some((begin, end))) =
        (points.first(), points.last(), editable_bounds(app))
    else {
        return;
    };
    let target = &app.parameter_lane.owner.as_ref().unwrap().target;
    let (low, high) = super::accepted_parameter_range(app,target);
    let bounded=super::standard_expression_limit(app,target).is_some();
    let lowest = points
        .iter()
        .map(|point| point.1)
        .fold(f64::INFINITY, f64::min);
    let highest = points
        .iter()
        .map(|point| point.1)
        .fold(f64::NEG_INFINITY, f64::max);
    let time = i128::from(delta_time).clamp(
        i128::from(begin) - i128::from(first),
        i128::from(end) - i128::from(last),
    );
    let value = if delta_value == 0.0 && !bounded {
        0.0
    } else {
        let minimum = low - lowest;
        let maximum = high - highest;
        if minimum > maximum {
            app.status = "The selected parameter points exceed the editable value range.".into();
            return;
        }
        delta_value.clamp(minimum, maximum)
    };
    if time == 0 && value == 0.0 {
        return;
    }
    let moved: Vec<_> = points
        .iter()
        .map(|&(position, original)| ((i128::from(position) + time) as i64,
            if bounded{(original+value).clamp(low,high)}else{original+value}))
        .collect();
    let original = app.editor.automation(target).unwrap().points.clone();
    let selected_times: BTreeSet<_> = points.iter().map(|point| point.0).collect();
    let moved_times: BTreeSet<_> = moved.iter().map(|point| point.0).collect();
    if original
        .iter()
        .any(|point| !selected_times.contains(&point.0) && moved_times.contains(&point.0))
    {
        app.status = "The moved points would overlap unselected parameter points.".into();
        return;
    }
    let mut replacement: BTreeMap<_, _> = original
        .into_iter()
        .filter(|point| !selected_times.contains(&point.0))
        .collect();
    replacement.extend(moved);
    if replace(app, replacement.into_iter().collect(), "Move Parameter Control Points") {
        app.parameter_lane.selected = moved_times;
        app.parameter_lane.anchor = app.parameter_lane.selected.first().copied();
    }
}

fn ready(app: &mut App) -> bool {
    reconcile(app);
    parameter_active(app) && capability_allowed(app) && app.gesture.is_none() && !app.editor.is_editing()
}

fn capability_allowed(app: &App) -> bool {
    app.parameter_lane.owner.as_ref()
        .is_none_or(|owner|super::parameter_unavailable(app,&owner.target).is_none())
}

fn editable(app: &App) -> bool {
    app.parameter_lane
        .owner
        .as_ref()
        .is_some_and(|owner| super::editable(app, &owner.target)
            && super::parameter_unavailable(app,&owner.target).is_none())
}

fn clipboard_text(app: &App) -> Result<Option<(String, usize)>, String> {
    let target=&app.parameter_lane.owner.as_ref().unwrap().target;
    let points=selected(app);if points.is_empty(){return Ok(None);}
    let count=points.len();let mut curve=app.editor.automation(target).cloned().unwrap_or_default();curve.points=points;
    let offset=app.editor.active_ref().ok_or("Select a note group first.")?.blick_offset;
    for (position,_) in &mut curve.points{*position=position.checked_add(offset).ok_or("Paste position is out of range.")?;}
    let key=if matches!(target,crate::model::Parameter::VocalMode(_)){format!("vocalMode_{}",target.label())}else{target.key().to_owned()};
    let data=Content{parameters:BTreeMap::from([(key,curve)]),position_set:true,..Default::default()};
    clipboard::write(&data).map(|text|Some((text,count)))
}

fn selected(app: &App) -> Vec<(i64, f64)> {
    let (Some(owner), Some((begin, end))) = (&app.parameter_lane.owner, editable_bounds(app))
    else {
        return Vec::new();
    };
    app.editor
        .automation(&owner.target)
        .into_iter()
        .flat_map(|curve| &curve.points)
        .filter(|point| {
            (begin..=end).contains(&point.0) && app.parameter_lane.selected.contains(&point.0)
        })
        .copied()
        .collect()
}

fn remove(app: &mut App, points: &[(i64, f64)], label: &str) -> bool {
    let target = &app.parameter_lane.owner.as_ref().unwrap().target;
    let times: BTreeSet<_> = points.iter().map(|point| point.0).collect();
    let replacement = app
        .editor
        .automation(target)
        .into_iter()
        .flat_map(|curve| &curve.points)
        .filter(|point| !times.contains(&point.0))
        .copied()
        .collect();
    replace(app, replacement, label)
}

fn insert(app: &mut App, source: Vec<(i64, f64)>, at: i64, label: &str) {
    let Some(&(first, _)) = source.first() else {
        return;
    };
    let Some((begin, end)) = editable_bounds(app) else {
        return;
    };
    let target = &app.parameter_lane.owner.as_ref().unwrap().target;
    let bounded=super::standard_expression_limit(app,target).is_some();
    let (low,high)=super::accepted_parameter_range(app,target);
    let mut inserted = Vec::with_capacity(source.len());
    for (time, value) in source {
        let shifted = i128::from(at) + i128::from(time) - i128::from(first);
        if shifted < i128::from(begin) || shifted > i128::from(end) {
            app.status = "The pasted parameter points exceed this note group.".into();
            return;
        }
        if !value.is_finite() {
            app.error = Some("The parameter clipboard contains an invalid value.".into());
            return;
        }
        inserted.push((shifted as i64, if bounded{value.clamp(low,high)}else{value}));
    }
    let times = inserted.iter().map(|point| point.0).collect();
    let count = inserted.len();
    let mut replacement: BTreeMap<_, _> = app
        .editor
        .automation(target)
        .into_iter()
        .flat_map(|curve| curve.points.iter().copied())
        .collect();
    replacement.extend(inserted);
    if replace(app, replacement.into_iter().collect(), label) {
        app.parameter_lane.selected = times;
        app.parameter_lane.anchor = app.parameter_lane.selected.first().copied();
        app.status = format!("Pasted {count} parameter points");
    }
}

pub fn can_simplify(app: &App) -> bool {
    if app.editor.is_editing() || app.gesture.is_some() || app.editor.current_track().is_instrumental()
    {
        return false;
    }
    if parameter_active(app) && capability_allowed(app) {
        let target = &app.parameter_lane.owner.as_ref().unwrap().target;
        return app
            .editor
            .automation(target)
            .is_some_and(|curve| curve.points.len() >= 3);
    }
    !app.editor.selected.is_empty()
}

pub fn simplify_selected(app: &mut App) {
    if !can_simplify(app) {
        return;
    }
    app.commit_lyric();
    let count = if parameter_active(app) && capability_allowed(app) {
        let target = app.parameter_lane.owner.as_ref().unwrap().target.clone();
        let points = selected(app);
        let range = if points.len() >= 2 {
            Some((points.first().unwrap().0, points.last().unwrap().0))
        } else {
            None
        };
        app.editor.simplify_parameters(Some(&target), range)
    } else {
        app.editor.simplify_parameters(None, None)
    };
    app.status = crate::lformat!("Simplified {count} parameter points");
}

fn replace(app: &mut App, points: Vec<(i64, f64)>, label: &str) -> bool {
    if !parameter_active(app) || !capability_allowed(app) {return false;}
    let target = app.parameter_lane.owner.as_ref().unwrap().target.clone();
    app.editor.begin(label);
    match app.editor.replace_automation_points(&target, points) {
        Ok(_) => {
            app.editor.finish();
            true
        }
        Err(error) => {
            app.editor.cancel();
            app.error = Some(error);
            false
        }
    }
}
