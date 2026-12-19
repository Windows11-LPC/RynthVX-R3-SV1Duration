use crate::{app::App, midi::recording::Quantization};
use eframe::egui::*;

pub fn dialog(app: &mut App, ctx: &Context) {
    if !app.recording.has_dialog() {
        return;
    }
    let mut choice = None;
    let modal = Modal::new(Id::new("recorded-midi-quantization"))
        .frame(super::prompt::form_frame())
        .show(ctx, |ui| {
            ui.set_width(400.0);
            ui.spacing_mut().item_spacing.y = 12.0;
            ui.heading(crate::i18n::t("Quantize Recorded Notes"));
            for mode in [Quantization::None, Quantization::Grid, Quantization::Smart] {
                if ui
                    .add_sized(
                        vec2(ui.available_width(), 32.0),
                        Button::new(crate::i18n::t(mode.label())),
                    )
                    .clicked()
                {
                    choice = Some(mode);
                }
            }
        });
    if modal.should_close() {
        choice = Some(Quantization::None);
    }
    if let Some(choice) = choice {
        app.finish_midi_take(choice);
    }
}

pub fn preview(app: &App, ui: &Ui, canvas: Rect) {
    let painter = ui.painter().with_clip_rect(canvas);
    let color = Color32::from_rgb(240, 77, 77);
    for (onset, duration, pitch) in app.recording.preview(app.editor.track) {
        let left = super::timeline::x_at(canvas, &app.view.piano, crate::model::beats(onset));
        let top = canvas.top() + (app.view.top_pitch - pitch as f32) * app.view.row_height + 1.0;
        let width = (crate::model::beats(duration) * f64::from(app.view.piano.beat_width)) as f32;
        let rect = Rect::from_min_size(
            pos2(left, top),
            vec2(width.max(2.0), app.view.row_height - 2.0),
        );
        painter.rect_filled(rect, 2.0, color.gamma_multiply(0.65));
        painter.rect_stroke(rect, 2.0, Stroke::new(1.0, color), StrokeKind::Inside);
    }
}
