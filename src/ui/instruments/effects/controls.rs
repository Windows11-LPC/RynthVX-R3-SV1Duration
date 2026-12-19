use crate::ui::{
    knob::{self, Scale},
    theme::*,
};
use eframe::egui::*;
use serde_json::{Value, json};

pub(super) fn number(v: &Value, key: &str, default: f64) -> f64 {
    v.get(key).and_then(Value::as_f64).unwrap_or(default)
}
pub(super) fn scale(
    min: f64,
    max: f64,
    default: f64,
    step: f64,
    logarithmic: bool,
    suffix: &'static str,
) -> Scale {
    Scale {
        min,
        max,
        default,
        display_step: step,
        logarithmic,
        skew: 1.0,
        suffix,
        display_factor: 1.0,
    }
}
pub(super) fn knobs(
    ui: &mut Ui,
    value: &mut Value,
    items: &[(&str, &str, Scale)],
    disabled: Option<&str>,
) {
    let width = ((ui.available_width()
        - ui.spacing().item_spacing.x * items.len().saturating_sub(1) as f32)
        / items.len().max(1) as f32)
        .max(1.0);
    ui.horizontal(|ui| {
        for (key, label, scale) in items {
            let source = number(value, key, scale.default);
            let id = ui.make_persistent_id(*key);
            ui.add_enabled_ui(disabled != Some(*key), |ui| {
                if let Some(v) = knob::show(
                    ui,
                    id,
                    width,
                    super::super::native_label(label),
                    source,
                    *scale,
                ) {
                    value[*key] = json!(v as f32);
                }
            });
        }
    });
}
pub(super) fn section(
    ui: &mut Ui,
    key: &str,
    label: &str,
    value: &mut Value,
    content: impl FnOnce(&mut Ui, &mut Value),
) {
    ui.painter().hline(
        ui.available_rect_before_wrap().x_range(),
        ui.next_widget_position().y,
        Stroke::new(1.0, EDGE()),
    );
    Frame::new().inner_margin(16).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 10.0;
        let mut enabled = value
            .get("enabled")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let previous = enabled;
        eframe::egui::collapsing_header::CollapsingState::load_with_default_open(
            ui.ctx(),
            ui.make_persistent_id(key),
            true,
        )
        .show_header(ui, |ui| {
            ui.label(RichText::new(crate::i18n::t(label)).font(section_title_font()));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let (rect, response) = ui.allocate_exact_size(vec2(28.0, 20.0), Sense::click());
                if response.clicked() {
                    enabled = !enabled;
                }
                let transition = ui.ctx().animate_bool_with_time(response.id.with("enabled"), enabled, 0.12);
                let rail = Rect::from_center_size(rect.center(), vec2(24.0, 8.0));
                ui.painter().rect_filled(rail, 4, EDGE().lerp_to_gamma(MUTED(), transition));
                let center = pos2(
                    lerp((rail.left() + 3.0)..=(rail.right() - 3.0), transition),
                    rail.center().y,
                );
                ui.painter().circle(center, 8.0, BUTTON(), Stroke::new(1.0, BORDER()));
                ui.painter().circle_filled(center, 3.0, MUTED().lerp_to_gamma(TEXT(), transition));

            });
        })
        .body_unindented(|ui| {
            ui.add_enabled_ui(enabled, |ui| content(ui, value));
        });
        if enabled != previous {
            value["enabled"] = json!(enabled);
        }
    });
}
