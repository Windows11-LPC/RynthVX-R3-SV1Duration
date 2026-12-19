use super::{
    icons::{Icon, IconButton},
    piano::Gesture,
    state::Lane,
    theme::*,
};
use crate::app::App;
use eframe::egui::*;

// The tab bar is 32 px tall; each tab uses its label width + 38 px, plus 20 px when
// a 12 px close button is present (ending 8 px from the tab's right edge).
pub(super) const HEIGHT: f32 = 32.0;
const CLOSE_SPAN: f32 = 20.0;
const CLOSE_WIDTH: f32 = 12.0;

pub(super) fn show(app: &mut App, ui: &mut Ui) {
    if app.editor.current_track().is_instrument() {
        super::instruments::lanes::tabs(app,ui);
        return;
    }
    let experiments_available=app.voice_inventory().and_then(|v|v.configuration.as_ref())
        .is_some();
    for lane in &mut app.view.lanes {
        if !lane.foreground.is_visible() || (!experiments_available && matches!(lane.foreground,crate::model::Parameter::Experimental{..})) {lane.foreground=crate::model::Parameter::Pitch;}
        if !lane.background.is_visible() || (!experiments_available && matches!(lane.background,crate::model::Parameter::Experimental{..})) {lane.background=crate::model::Parameter::Loudness;}
    }
    let mut close = None;
    ScrollArea::horizontal()
        .id_salt("lane-tabs-scroll")
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                let phonemes_tab = tab(ui, Icon::Phonemes, crate::i18n::t("Phoneme Timing"), app.view.phonemes, None).0;
                if phonemes_tab.clicked() {
                    app.view.phonemes = !app.view.phonemes;
                } else if phonemes_tab.secondary_clicked() {
                    app.view.phonemes = false;
                }
                for lane in &mut app.view.lanes {
                    let (response, closed) = tab(
                        ui,
                        Icon::Curve,
                        &format!("{}/{}", crate::ui::parameter_label(&lane.foreground), crate::ui::parameter_label(&lane.background)),
                        lane.visible,
                        Some(lane.id),
                    );
                    if closed {
                        close = Some(lane.id);
                    } else if response.clicked() || response.secondary_clicked() {
                        lane.visible = !lane.visible;
                    }
                }
                if add_button(ui,app.view.lanes.len()<16).clicked()
                {
                    app.view.lanes.push(Lane::new());
                }
            });
        });
    if let Some(id) = close {close_lane(app,ui,id);}
}
fn close_lane(app: &mut App, ui: &Ui, id: u64) {
        app.view.lanes.retain(|lane| lane.id != id);
        if matches!(app.gesture, Some(Gesture::Parameter { lane, .. }) if lane == id)
            || matches!(&app.gesture,Some(Gesture::Curve(g)) if g.lane==id) {
            app.editor.finish();
            app.gesture = None;
        }
        ui.ctx().request_repaint();
}
pub(crate) fn add_button(ui:&mut Ui,enabled:bool)->Response {
    ui.add_enabled(enabled,IconButton::new(Icon::Plus,crate::i18n::t("Add Parameter Panel")).size(vec2(30.0,HEIGHT)).icon_size(14.0))
}

pub(crate) fn tab(ui: &mut Ui, icon: Icon, text: &str, active: bool, lane: Option<u64>) -> (Response, bool) {
    let color = if active { TEXT() } else { MUTED() };
    let galley = ui
        .painter()
        .layout_no_wrap(text.into(), FontId::proportional(12.0), color);
    let close_span = if lane.is_some() { CLOSE_SPAN } else { 0.0 };
    let (rect, _) = ui.allocate_exact_size(
        vec2(galley.size().x + 38.0 + close_span, HEIGHT),
        Sense::hover(),
    );
    let label_rect = Rect::from_min_max(rect.min, rect.max - vec2(close_span, 0.0));
    let id = ui.id().with(("lane-tab", lane));
    let response = ui.interact(label_rect, id, Sense::click());
    response.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, active, text));
    if ui.is_enabled() && ui.rect_contains_pointer(rect) {
        ui.painter().rect_filled(rect, 0, BUTTON());
    }
    icon.paint(
        ui,
        Rect::from_center_size(pos2(rect.left() + 15.0, rect.center().y), Vec2::splat(16.0)),
        color,
    );
    ui.painter().galley(
        pos2(rect.left() + 30.0, rect.center().y - galley.size().y / 2.0),
        galley,
        color,
    );
    let mut closed = false;
    if lane.is_some() {
        let close_rect = Rect::from_center_size(
            pos2(label_rect.right() + CLOSE_WIDTH / 2.0, rect.center().y),
            Vec2::splat(CLOSE_WIDTH + 4.0),
        );

        let close = ui.interact(close_rect, id.with("close"), Sense::click());
        close.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, crate::lformat!("Close {text}")));
        let hovered = close.hovered();
        if hovered {
            let fill = if close.is_pointer_button_down_on() {
                BUTTON().lerp_to_gamma(TEXT(), 0.40)
            } else {
                BUTTON().lerp_to_gamma(TEXT(), 0.28)
            };
            ui.painter().rect_filled(close_rect, 3, fill);
            ui.painter().rect_stroke(
                close_rect,
                3,
                Stroke::new(1.0, BORDER().lerp_to_gamma(TEXT(), 0.25)),
                StrokeKind::Inside,
            );
        }
        Icon::Close.paint(
            ui,
            Rect::from_center_size(close_rect.center(), Vec2::splat(CLOSE_WIDTH - 2.0)),
            if hovered { Color32::WHITE } else { MUTED() },
        );
        closed = close.clicked();
        close
            .on_hover_cursor(CursorIcon::Default)
            .on_hover_text(crate::i18n::t("Close Parameter Panel"));
    }
    ui.painter().vline(
        rect.right(),
        rect.top() + 5.0..=rect.bottom() - 5.0,
        Stroke::new(1.0, BORDER()),
    );
    (response.on_hover_cursor(CursorIcon::Default), closed)
}
