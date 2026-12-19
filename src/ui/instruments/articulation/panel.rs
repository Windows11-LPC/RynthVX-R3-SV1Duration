use super::*;
use crate::ui::icons::{Icon, IconButton};

pub(in crate::ui::instruments) fn show(app: &mut App, ui: &mut Ui) {
    let groups = visible_groups(app);
    if !groups.is_empty() {
        super::super::section(ui, crate::i18n::t("Technique"), |ui| {
            for group in groups {
                technique_row(app, ui, group);
            }
        });
    }
    ui.painter().hline(
        ui.available_rect_before_wrap().x_range(),
        ui.next_widget_position().y,
        Stroke::new(1.0, EDGE()),
    );
    Frame::new().inner_margin(16).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 10.0;
        // Smart-articulation and list/grid controls belong to the Articulation
        // header; technique selectors live in a separate section.
        collapsing_header::CollapsingState::load_with_default_open(
            ui.ctx(),
            ui.make_persistent_id("instrument-articulation-panel"),
            true,
        )
        .show_header(ui, |ui| {
            let title_width = (ui.available_width() - 52.0).max(1.0);
            ui.allocate_ui_with_layout(
                vec2(title_width, 24.0),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.add(
                        Label::new(
                            RichText::new(crate::i18n::t("Articulation")).font(section_title_font()),
                        )
                        .truncate(),
                    );
                },
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let icon = if app.preferences.instrument_articulation_grid {
                    Icon::ViewDetailed
                } else {
                    Icon::ViewCompact
                };
                if ui
                    .add(
                        IconButton::new(icon, crate::i18n::t("Articulation Layout"))
                            .size(vec2(22.0, 24.0))
                            .icon_size(16.0),
                    )
                    .clicked()
                {
                    app.preferences.instrument_articulation_grid =
                        !app.preferences.instrument_articulation_grid;
                }
                if ui
                    .add_enabled(
                        super::super::smart::can_toggle(app),
                        IconButton::new(
                            Icon::SmartArticulation,
                            crate::i18n::t("Smart Articulations"),
                        )
                        .size(vec2(22.0, 24.0))
                        .icon_size(16.0)
                        .tint(accent(ui))
                        .selected(super::super::smart::chosen(app)),
                    )
                    .clicked()
                {
                    super::super::smart::toggle(app);
                }
            });
        })
        .body_unindented(|ui| {
            ui.spacing_mut().item_spacing.y = 3.0;
            let supported = supported(app);
            let toggles: Vec<_> = TOGGLES
                .into_iter()
                .filter(|(name, ..)| shown(&supported, name))
                .collect();
            if app.preferences.instrument_articulation_grid {
                super::grid::show(app, ui, &toggles);
            } else {
                for (name, icon, description) in toggles {
                    articulation_row(app, ui, name, icon, description);
                }
            }
            if trill_supported(app) {
                interval(app, ui);
            }
        });
    });
}

fn technique_row(app: &mut App, ui: &mut Ui, group: &'static Group) {
    let options = items(group, &supported(app));
    let current = value(app, group);
    let mut others = active(app);
    others.retain(|value| !group.items.iter().any(|(name, _)| name == value));
    let blocked = rules::blocked(&others);
    ui.label(
        RichText::new(super::super::native_label(group.label))
            .size(11.0)
            .color(MUTED()),
    );
    let mut picked = None;
    // Each supported technique group uses one compact segmented row.
    ui.add_enabled_ui(can_edit(app), |ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::hover());
        ui.painter().rect_filled(rect, 4, BUTTON());
        let width = rect.width() / options.len().max(1) as f32;
        for (index, (name, description)) in options.iter().copied().enumerate() {
            let segment = Rect::from_min_size(
                rect.min + vec2(index as f32 * width, 0.0),
                vec2(width, rect.height()),
            );
            let response = ui.interact(
                segment,
                ui.id().with(("technique-segment", group.default, name)),
                if ui.is_enabled() && !blocked.contains(name) {
                    Sense::click()
                } else {
                    Sense::hover()
                },
            );
            let selected = current == Some(name);
            if selected || response.hovered() {
                ui.painter().rect_filled(
                    segment,
                    4,
                    if selected {
                        BUTTON_ACTIVE()
                    } else {
                        BUTTON_HOVER()
                    },
                );
            }
            if selected {
                ui.painter().rect_stroke(
                    segment.shrink(0.5),
                    4,
                    Stroke::new(0.7, MUTED()),
                    StrokeKind::Inside,
                );
            }
            let color = if ui.is_enabled() && !blocked.contains(name) {
                TEXT()
            } else {
                MUTED()
            };
            let mut job = text::LayoutJob::simple_singleline(
                label(name).to_owned(),
                FontId::proportional(11.0),
                color,
            );
            job.wrap = text::TextWrapping {
                max_width: (width - 8.0).max(1.0),
                max_rows: 1,
                break_anywhere: true,
                overflow_character: None,
            };
            let galley = ui.painter().layout_job(job);
            ui.painter()
                .with_clip_rect(segment.intersect(ui.clip_rect()))
                .galley(segment.center() - galley.size() * 0.5, galley, color);
            response.widget_info(|| {
                WidgetInfo::selected(
                    WidgetType::Button,
                    ui.is_enabled() && !blocked.contains(name),
                    selected,
                    label(name),
                )
            });
            if response.clicked() && ui.is_enabled() && !blocked.contains(name) {
                picked = Some(name);
            }
            response.on_hover_text(crate::i18n::t(description));
        }
    });
    if let Some(name) = picked
        && current != Some(name)
    {
        choose(app, group, name);
    }
    ui.add_space(8.0);
}

fn articulation_row(app: &mut App, ui: &mut Ui, name: &'static str, icon: Icon, description: &str) {
    let is_enabled = enabled(app, name);
    let selected = chosen(app, name);
    let response = ui
        .add_enabled_ui(is_enabled, |ui| {
            let (rect, response) =
                ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::click());
            if response.hovered() || selected {
                ui.painter().rect_filled(rect, 3, BUTTON());
            }
            let mut clipped = ui.new_child(UiBuilder::new().max_rect(rect));
            clipped.set_clip_rect(rect.intersect(ui.clip_rect()));
            icon.paint(
                &clipped,
                Rect::from_center_size(rect.left_center() + vec2(18.0, 0.0), vec2(24.0, 24.0)),
                accent(ui).gamma_multiply(if is_enabled { 1.0 } else { 0.35 }),
            );
            for (text, offset, font, color) in [
                (
                    label(name),
                    6.0,
                    12.0,
                    if is_enabled { TEXT() } else { MUTED() },
                ),
                (crate::i18n::t(description), 24.0, 11.0, MUTED()),
            ] {
                let mut job = text::LayoutJob::simple_singleline(
                    text.to_owned(),
                    FontId::proportional(font),
                    color,
                );
                job.wrap = text::TextWrapping {
                    max_width: (rect.width() - 40.0).max(1.0),
                    max_rows: 1,
                    break_anywhere: true,
                    overflow_character: Some('…'),
                };
                let galley = ui.painter().layout_job(job);
                clipped
                    .painter()
                    .galley(rect.min + vec2(40.0, offset), galley, color);
            }
            response
        })
        .inner;
    if response.clicked() {
        toggle(app, name);
    }
}
