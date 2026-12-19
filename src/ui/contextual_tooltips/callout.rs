use super::Tip;
use crate::{
    app::App,
    ui::{
        icons::{Icon, IconButton},
        state::Column,
        theme::*,
    },
};
use eframe::egui::*;

pub(super) fn show(app: &mut App, ctx: &Context, id: Id, tip: Tip, open: &mut bool) {
    let width = 300.0_f32.min((ctx.content_rect().width() - 60.0).max(80.0));
    let bottom = if app.preferences.show_status_bar {
        23.0
    } else {
        0.0
    };
    let mut suppress = false;
    let mut open_render = false;
    let shown = Area::new(id.with("callout"))
        .order(Order::Tooltip)
        .movable(false)
        .interactable(true)
        .constrain_to(ctx.content_rect().shrink(10.0))
        .anchor(Align2::RIGHT_BOTTOM, vec2(-16.0, -bottom - 16.0))
        .show(ctx, |ui| {
            // Title/body uses 16 px horizontal padding inside a 10 px screen inset.
            Frame::popup(ui.style())
                .fill(CANVAS())
                .stroke(Stroke::new(1.0, DIVIDER()))
                .corner_radius(6)
                .inner_margin(Margin::symmetric(16, 12))
                .show(ui, |ui| {
                    ui.set_width(width);
                    ui.spacing_mut().item_spacing.y = 6.0;
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(crate::i18n::t(tip.title())).strong());
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .add(
                                    IconButton::new(Icon::Close, crate::i18n::t("Dismiss"))
                                        .size(Vec2::splat(20.0))
                                        .icon_size(12.0),
                                )
                                .clicked()
                            {
                                *open = false;
                            }
                        });
                    });
                    ui.add(Label::new(crate::i18n::t(tip.body())).wrap());
                    if matches!(tip, Tip::RenderFailure) {
                        open_render = ui.link(crate::i18n::t("Open Render tab")).clicked();
                    }
                    if matches!(tip, Tip::RenderFailure) {
                        ui.add_space(4.0);
                        ui.checkbox(&mut suppress, crate::i18n::t("Don't show this again."));
                    }
                });
            ui.painter().clone()
        });
    let rect = shown.response.rect;
    let x = rect.right() - 24.0;
    shown.inner.with_clip_rect(ctx.content_rect())
        .add(Shape::convex_polygon(
            vec![
                pos2(x - 6.0, rect.bottom()),
                pos2(x, rect.bottom() + 8.0),
                pos2(x + 6.0, rect.bottom()),
            ],
            CANVAS(),
            Stroke::NONE,
        ));
    if suppress {
        match tip {
            Tip::RenderFailure => app.preferences.render_failure_tip_suppressed = true,
            Tip::R2Compatibility => app.preferences.r2_compatibility_tip_seen = true,
        }
        *open = false;
    }
    if open_render {
        app.view.open(Column::Render);
        *open = false;
    }
    let outside_click = ctx.input(|input| {
        input.pointer.any_pressed()
            && input
                .pointer
                .interact_pos()
                .is_some_and(|point| !rect.contains(point))
    });
    if outside_click || ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape)) {
        *open = false;
    }
}
