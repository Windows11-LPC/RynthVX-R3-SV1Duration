use crate::ui::{child, theme::*};
use eframe::egui::*;

pub(super) fn row(ui: &mut Ui, label: &str, content: impl FnOnce(&mut Ui)) {
    row_with_hint(ui, label, None, |ui| {
        content(ui);
        None
    });
}

pub(super) fn row_with_hint(
    ui: &mut Ui,
    label: &str,
    hint: Option<&str>,
    content: impl FnOnce(&mut Ui) -> Option<Response>,
) {
    row_sized(ui, label, hint, 200.0, content);
}

pub(super) fn row_sized(
    ui: &mut Ui,
    label: &str,
    hint: Option<&str>,
    requested_width: f32,
    content: impl FnOnce(&mut Ui) -> Option<Response>,
) {
    let hint = hint.or_else(|| super::help::text(label));
    let width = ui.available_width();
    let stacked = requested_width > (width - 120.0).max(width * 0.5);
    let control_width = requested_width.min(width);
    let label_width = if stacked { width } else { (width - control_width - 12.0).max(1.0) };
    let label_height = ui
        .painter()
        .layout(
            label.to_owned(),
            TextStyle::Body.resolve(ui.style()),
            TEXT(),
            (label_width - if hint.is_some() { 20.0 } else { 0.0 }).max(1.0),
        )
        .size()
        .y;
    let row_height = if stacked { label_height + 8.0 + 36.0 } else { 36.0_f32.max(label_height + 8.0) };
    let (rect, row_response) = ui.allocate_exact_size(
        vec2(width, row_height),
        Sense::hover(),
    );
    let controls = Rect::from_min_max(
        pos2(rect.right() - control_width, if stacked { rect.bottom() - 32.0 } else { rect.top() + 4.0 }),
        rect.max - vec2(0.0, 4.0),
    );
    let label_rect = if stacked {
        Rect::from_min_size(rect.min, vec2(width, label_height + 8.0))
    } else {
        Rect::from_min_max(rect.min, pos2(controls.left() - 12.0, rect.bottom()))
    };
    let mut title = child(ui, label_rect, row_response.id.with("label"));
    title.with_layout(Layout::left_to_right(Align::Center), |ui| {
        if let Some(hint) = hint {
            let label = ui.painter().layout(
                label.to_owned(),
                TextStyle::Body.resolve(ui.style()),
                TEXT(),
                (ui.available_width() - 20.0).max(1.0),
            );
            let (rect, _) = ui.allocate_exact_size(label.size(), Sense::hover());
            ui.painter().galley(rect.min, label, TEXT());
            super::help::circle(ui, hint);
        } else {
            ui.add(
                Label::new(RichText::new(label).color(TEXT()))
                    .selectable(false)
                    .wrap(),
            );
        }
    });
    let mut control = child(ui, controls, row_response.id.with("control"));
    control.with_layout(Layout::right_to_left(Align::Center), content);
}

pub(super) fn toggle(ui: &mut Ui, label: &str, value: &mut bool) {
    toggle_hint(ui, label, None, value);
}

pub(super) fn text_field(ui: &mut Ui, edit: TextEdit<'_>) -> Response {
    let height = ui.spacing().interact_size.y;
    ui.add(
        edit.min_size(vec2(0.0, height))
            .vertical_align(Align::Center)
            .margin(vec2(8.0, 0.0)),
    )
}

/// Reserve each button independently: egui rounds individual text/frame sizes
/// to physical pixels, so rounding their summed text widths can clip the row.
pub(super) fn button_width(ui: &Ui, text: &str) -> f32 {
    let width = ui.painter().layout_no_wrap(
        text.to_owned(), TextStyle::Body.resolve(ui.style()), TEXT(),
    ).size().x.ceil();
    (width + 2.0 * ui.spacing().button_padding.x + 2.0)
        .max(ui.spacing().interact_size.x)
}

pub(super) fn toggle_hint(ui: &mut Ui, label: &str, hint: Option<&str>, value: &mut bool) {
    row_with_hint(ui, label, hint, |ui| {
        let response = super::checkbox::show(ui, value);
        response.widget_info(|| {
            WidgetInfo::selected(WidgetType::Checkbox, ui.is_enabled(), *value, label)
        });
        Some(response)
    });
}

pub(super) fn section(ui: &mut Ui, title: &str) {
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new(title).font(super::settings_font(13.0)));
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
        ui.painter()
            .hline(rect.x_range(), rect.center().y, Stroke::new(1.0, DIVIDER()));
    });
    ui.add_space(5.0);
}

pub(super) fn description(ui: &mut Ui, text: &str) {
    ui.add(
        Label::new(RichText::new(text).size(12.0).color(MUTED()))
            .selectable(false)
            .wrap(),
    );
    ui.add_space(4.0);
}

pub(super) fn speaker(ui: &Ui, rect: Rect) {
    let r = Rect::from_center_size(rect.center().round(), vec2(10.0, 16.0));
    ui.painter()
        .rect_stroke(r, 2, Stroke::new(1.0, MUTED()), StrokeKind::Inside);
    for (offset, radius) in [(-4.0, 1.5), (3.0, 2.5)] {
        ui.painter().circle_stroke(
            r.center() + vec2(0.0, offset),
            radius,
            Stroke::new(1.0, MUTED()),
        );
    }
}

pub(super) fn keyboard(ui: &Ui, rect: Rect) {
    let r = Rect::from_center_size(rect.center(), vec2(18.0, 11.0));
    ui.painter()
        .rect_stroke(r, 1, Stroke::new(1.0, MUTED()), StrokeKind::Inside);
    for y in 0..2 {
        for x in 0..5 {
            ui.painter().circle_filled(
                r.min + vec2(3.0 + x as f32 * 3.0, 3.0 + y as f32 * 2.5),
                0.6,
                MUTED(),
            );
        }
    }
    ui.painter().line_segment(
        [r.center() + vec2(-3.0, 3.0), r.center() + vec2(3.0, 3.0)],
        Stroke::new(1.0, MUTED()),
    );
}

/// Width needed by the longest option, including the dropdown arrow and button padding.
pub(super) fn option_width<'a>(ui: &Ui, labels: impl IntoIterator<Item = &'a str>) -> f32 {
    let text = labels
        .into_iter()
        .map(|label| {
            WidgetText::from(label)
                .into_galley(
                    ui,
                    Some(TextWrapMode::Extend),
                    f32::INFINITY,
                    TextStyle::Button,
                )
                .size()
                .x
        })
        .fold(0.0_f32, f32::max);
    text + ui.spacing().icon_width + ui.spacing().icon_spacing + 2.0 * ui.spacing().button_padding.x
}

pub(super) fn commentary(ui: &mut Ui, text: &str) {
    Frame::new()
        .fill(PANEL())
        .corner_radius(0)
        .inner_margin(12)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(
                Label::new(RichText::new(text).size(12.0).color(MUTED()))
                    .selectable(false)
                    .wrap(),
            );
        });
    ui.add_space(4.0);
}
