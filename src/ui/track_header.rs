mod source;
mod menu;
mod knob;
mod strip;
pub use menu::show as context_menu;
pub(super) use strip::finish_drag;

use super::{icons::Icon, theme::*};
use crate::{app::App, model::Track};
use eframe::egui::*;

pub fn show(app: &mut App, ui: &mut Ui, rect: Rect, track: &Track) {
    let header_body = Rect::from_min_max(rect.min + vec2(strip::HIT_WIDTH, 0.0), rect.max);
    let response = ui.interact(header_body, Id::new(("track", track.id)), Sense::click_and_drag());
    if response.clicked() {
        app.commit_lyric();
        let modifiers=ui.input(|i|i.modifiers);
        app.editor.select_track_header(track.id,modifiers.command||modifiers.ctrl,modifiers.shift);
    }
    if response.drag_started_by(PointerButton::Primary) {
        strip::begin_drag(app, ui.ctx(), track.id);
    }
    let name_rect = Rect::from_min_max(
        rect.min + vec2(16.0, 5.0),
        pos2(rect.right() - 95.0, rect.top() + 29.0),
    );
    if response.double_clicked()
        && response.interact_pointer_pos().is_some_and(|p| name_rect.contains(p))
    {
        super::rename::start_track(app, track.id, &track.name);
    }
    response.context_menu(|ui| context_menu(app, ui, track));
    strip::show(app, ui, rect, track);
    let text_rect = Rect::from_min_max(
        rect.min + vec2(16.0, 0.0),
        pos2(rect.right() - 95.0, rect.bottom()),
    );
    let painter = ui
        .painter()
        .with_clip_rect(ui.clip_rect().intersect(text_rect));
    if !super::rename::track_field(app, ui, name_rect, track.id) {
        painter.text(
            rect.min + vec2(18.0, 17.0),
            Align2::LEFT_CENTER,
            &track.name,
            FontId::proportional(12.0),
            TEXT(),
        );
    }
    source::show(app, ui, rect, text_rect, track);
    let morphing = app.synthesis.morph_pending(track.id);
    if morphing || app.synthesis.morph_error(track.id).is_some() {
        let at = pos2(text_rect.right() - 3.0, rect.top() + 17.0);
        let (label, color) = if morphing { (crate::i18n::t("ROCOFLEX_MORPHING"), MUTED()) }
        else { (crate::i18n::t("ROCOFLEX_RENDER_ERROR"), Color32::LIGHT_RED) };
        let galley = painter.layout_no_wrap(label.to_owned(), FontId::proportional(10.0), color);
        let badge = Rect::from_min_size(at - vec2(galley.size().x + 4.0, galley.size().y * 0.5), galley.size()).expand2(vec2(4.0, 1.0));
        if badge.left() > text_rect.left() + 52.0 {
            painter.rect_filled(badge, 3, PANEL());
            painter.galley(badge.min + vec2(4.0, 1.0), galley, color);
            if let Some(error) = app.synthesis.morph_error(track.id) {
                ui.interact(badge, response.id.with("morph-error"), Sense::hover()).on_hover_text(crate::i18n::message(error));
            }
        }
    }
    if rect.width() < 210.0 {
        return;
    }
    for (field, label, center, min, max, reset) in [
        (
            "gainDecibel",
            crate::i18n::t("Volume"),
            pos2(rect.right() - 79.0, rect.top() + 23.0),
            -48.0,
            12.0,
            0.0,
        ),
        (
            "pan",
            crate::i18n::t("Pan"),
            pos2(rect.right() - 49.0, rect.top() + 23.0),
            -1.0,
            1.0,
            0.0,
        ),
    ] {
        let old = track
            .mixer
            .get(field)
            .and_then(serde_json::Value::as_f64)
            .unwrap_or(reset);
        let (value, response) = knob::show(ui, (track.id, field), center, old, min, max, reset, label);
        if response.drag_started() || response.double_clicked() {
            app.editor.begin(crate::i18n::t("Adjust Mix"));
        }
        if value != old {
            app.editor.update_track_mixer(track.id, field, value.into());
        }
        if response.drag_stopped() || response.double_clicked() {
            app.editor.finish();
        }
        if field == "pan" {
            Icon::Pan.paint(
                ui,
                Rect::from_center_size(pos2(center.x, rect.top() + 43.0), vec2(13.0, 13.0)),
                crate::ui::theme::MUTED().lerp_to_gamma(crate::ui::theme::TEXT(), 0.1),
            );
        } else {
            let x = center.x - 6.0;
            for i in 0..6 {
                ui.painter().vline(
                    x + i as f32 * 2.0,
                    rect.top() + 45.0 - (1.0 + i as f32)..=rect.top() + 45.0,
                    Stroke::new(1.0, MUTED().gamma_multiply(0.55)),
                );
            }
        }
    }
    for (field, text, y) in [("mute", "M", 10.0), ("solo", "S", 30.0)] {
        let value = track
            .mixer
            .get(field)
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false);
        let r = Rect::from_min_size(pos2(rect.right() - 27.0, rect.top() + y), vec2(16.0, 16.0));
        let response = ui.interact(r, Id::new((track.id, field)), Sense::click());
        ui.painter().rect_filled(
            r,
            2,
            if value {
                crate::ui::track_color::TrackColors::new(track).accent
            } else if response.hovered() {
                BUTTON_HOVER()
            } else {
                BUTTON()
            },
        );
        ui.painter().text(
            r.center(),
            Align2::CENTER_CENTER,
            text,
            FontId::proportional(9.0),
            if value { CANVAS() } else { TEXT() },
        );
        if response
            .on_hover_text(if field == "mute" {
                crate::i18n::t("Mute Track")
            } else {
                crate::i18n::t("Solo Track")
            })
            .clicked()
        {
            app.editor.begin(crate::i18n::t("Track Mix"));
            app.editor.update_track_mixer(track.id, field, (!value).into());
            app.editor.finish();
        }
    }
}
