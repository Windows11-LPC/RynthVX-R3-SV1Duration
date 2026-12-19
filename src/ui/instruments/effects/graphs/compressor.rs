use crate::{synthesis::effects::analysis::CompressorMeter, ui::theme::*};
use eframe::egui::*;
use serde_json::{Value, json};

pub(in crate::ui::instruments::effects) struct Compressor {
    rect: Rect,
    active: bool,
}

impl Compressor {
    pub fn interact(ui: &mut Ui, value: &mut Value) -> Self {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 148.0), Sense::hover());
        let threshold = super::super::number(value, "threshold", -10.0) as f32;
        let y = rect.bottom() - (threshold + 70.0) / 82.0 * rect.height();
        let response = ui
            .interact(
                Rect::from_center_size(pos2(rect.center().x, y), vec2(rect.width(), 10.0))
                    .intersect(rect),
                ui.make_persistent_id("compressor-threshold"),
                Sense::drag(),
            )
            .on_hover_cursor(CursorIcon::ResizeVertical);
        if (response.dragged() || response.drag_stopped())
            && let Some(pointer) = response.interact_pointer_pos()
        {
            value["threshold"] = json!(
                ((rect.bottom() - pointer.y) / rect.height() * 82.0 - 70.0).clamp(-70.0, 12.0)
            );
        }
        Self {
            rect,
            active: response.hovered() || response.dragged(),
        }
    }

    pub fn paint(&self, ui: &Ui, value: &Value, history: &[(f64, CompressorMeter)], seconds: Option<f64>) {
        let rect = self.rect;
        let painter = super::background(ui, rect);
        let y = |db: f32| rect.bottom() - ((db + 70.0) / 82.0).clamp(0.0, 1.0) * rect.height();
        if ui.is_enabled()
            && let Some(seconds) = seconds
        {
            let mut points: Vec<_> = history
                .iter()
                .map(|(time, sample)| {
                    (
                        pos2(
                            rect.right() - ((seconds - time) / 3.0) as f32 * rect.width(),
                            y(sample.input_db),
                        ),
                        sample,
                    )
                })
                .collect();
            if let Some(&(point, sample)) = points.last()
                && point.x < rect.right()
            {
                points.push((pos2(rect.right(), point.y), sample));
            }
            let input: Vec<_> = points.iter().map(|(point, _)| *point).collect();
            super::filled_curve(
                &painter,
                &input,
                rect.bottom(),
                MUTED().gamma_multiply(0.25),
            );
            if input.len() >= 2 {
                painter.add(Shape::line(input, Stroke::new(1.0, MUTED())));
            }
            let reduction: Vec<_> = points
                .iter()
                .map(|(point, sample)| pos2(point.x, y(sample.gain_db)))
                .collect();
            if reduction.len() >= 2 {
                painter.add(Shape::line(reduction, Stroke::new(1.0, TEXT())));
            }
        }
        let threshold = super::super::number(value, "threshold", -10.0) as f32;
        painter.hline(
            rect.x_range(),
            y(threshold),
            Stroke::new(1.0, if self.active { TEXT() } else { MUTED() }),
        );
    }
}
