use super::scene::SceneGroup;
use crate::{app::App,model::{GroupRef,Note},synthesis::plan::OwnerId,ui::{group_geometry,theme::*}};
use eframe::egui::*;
use std::collections::BTreeMap;

fn readback(app:&App,reference:&GroupRef,note:&Note)->(String,Option<String>) {
    let mut phones=BTreeMap::new();let mut error=None;
    for snapshot in app.synthesis.phonemes(OwnerId::new(reference.id)) {
        let Some(source_note)=snapshot.input.notes.iter().find(|n|crate::ui::phoneme_alphabet::matches(app,reference,note,n,&snapshot.input.voice)) else {continue;};
        for phone in snapshot.phones.for_note(note.id) {
            if let Some(source)=phone.source.filter(|s|s.note_id==note.id) {
                // Published labels already use the job's selected alphabet.
                // Only convert an older snapshot while a toggle is rerendering.
                let token=match crate::ui::phoneme_alphabet::label(app,reference,note,source_note,snapshot.input.voice.dictionary.as_ref(),phone) {
                    Ok(value)=>value,Err(message)=>{error=Some(message);phone.token.to_string()}
                };
                phones.insert(source.phone_index,token);
                if let Some(message)=&phone.error && note.onset==source_note.onset.0 && note.duration==source_note.duration
                    && note.pitch==source_note.pitch && note.attributes.get("muted")==source_note.attributes.get("muted") {
                    error=Some(message.to_string());
                }
            }
        }
    }
    let text=phones.into_values().collect::<Vec<_>>().join(" ");
    (text,error)
}
pub(super) fn text(app:&App,ctx:&Context,reference:&GroupRef,note:&Note)->String {
    if !note.phonemes.is_empty() {
        return crate::ui::phoneme_candidates::manual_text(app, ctx, note)
            .unwrap_or_else(|_| note.phonemes.clone());
    }
    readback(app,reference,note).0
}
pub(super) fn error(app:&App,reference:&GroupRef,note:&Note)->Option<String> {
    for snapshot in app.synthesis.phonemes(OwnerId::new(reference.id)) {
        let Some(error) = snapshot.phones.for_note(note.id).find_map(|phone| phone.error.as_ref()) else { continue; };
        if snapshot.input.notes.iter().any(|n| crate::ui::phoneme_alphabet::matches(app,reference,note,n,&snapshot.input.voice)
            && note.pitch == n.pitch && note.attributes.get("muted") == n.attributes.get("muted"))
        {
            return Some(error.to_string());
        }
    }
    None
}
fn label_rect(app:&App,canvas:Rect,reference:&GroupRef,note:&Note)->Option<Rect> {
    let r=group_geometry::visible_note_rect(note,reference,canvas,&app.view.piano,app.view.top_pitch,app.view.row_height)?;
    Some(Rect::from_min_max(pos2(r.left(),r.top()-18.0),pos2(r.right(),r.top())).intersect(canvas))
}
pub(super) fn hit(app:&App,groups:&[SceneGroup],canvas:Rect,pointer:Pos2)->Option<(GroupRef,Note)> {
    groups.iter().rev().find_map(|group|group.notes.iter().rev().find(|note|
        label_rect(app,canvas,&group.reference,note).is_some_and(|r|r.contains(pointer)))
        .map(|note|(group.reference.clone(),note.clone())))
}
pub(super) fn draw(app:&App,ui:&Ui,canvas:Rect,groups:&[SceneGroup]) {
    let painter=ui.painter().with_clip_rect(canvas.intersect(ui.clip_rect()));
    for group in groups {
        let issues=crate::synthesis::plan::note_issues::timeline(group.notes.iter().map(|n|
            (n.id,n.onset,n.duration,n.pitch.saturating_add(group.reference.pitch_offset),n.muted())),app.editor.current_track().is_instrument());
        for note in &group.notes {
            let Some(label)=label_rect(app,canvas,&group.reference,note) else {continue;};
            let (computed,error)=readback(app,&group.reference,note);
            let error=issues.get(&note.id).cloned().or(error);
            let manual = if note.phonemes.is_empty() { String::new() }
                else { crate::ui::phoneme_candidates::manual_text(app, ui.ctx(), note).unwrap_or_else(|_| note.phonemes.clone()) };
            let value=if error.is_some() {"!"} else if !note.phonemes.is_empty() {manual.as_str()}else{&computed};
            let note_rect = super::canvas::note_rect(note,group.reference.blick_offset,group.reference.pitch_offset,canvas,app);
            let color = if error.is_some() {Color32::LIGHT_RED}
                else if !note.phonemes.trim().is_empty() {GREEN} else {TEXT()};
            let bounds = super::note_label::bounds(Rect::from_min_max(
                pos2(note_rect.left(), note_rect.top()-18.0), note_rect.right_top(),
            ));
            if let Some(galley) = super::note_label::fit(&painter, bounds, value, FontId::proportional(12.0), color) {
                painter.with_clip_rect(label).galley(
                    pos2(bounds.left(), bounds.center().y-galley.size().y*0.5), galley, color,
                );
            }
            if let Some(error)=error {
                let note_rect=super::canvas::note_rect(note,group.reference.blick_offset,group.reference.pitch_offset,canvas,app);
                ui.interact(label.union(note_rect).intersect(canvas),ui.id().with(("note-phoneme-error",group.reference.id,note.id)),Sense::hover())
                    .on_hover_text(crate::i18n::message(&error));
            }
        }
    }
}
