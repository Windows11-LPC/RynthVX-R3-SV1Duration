use crate::{app::App, model::beats, ui::timeline};
use eframe::egui::*;
fn x(app: &App, r: Rect, seconds: f64) -> f32 {
    timeline::x_at(
        r,
        &app.view.piano,
        beats(app.editor.project.time.position_at(seconds)),
    )
}
pub fn waveform_lane(app: &App, ui: &Ui) {
    let r = ui.max_rect();
    let canvas = Rect::from_min_max(r.min + vec2(crate::ui::timeline::GUTTER, 0.0), r.max);
    ui.painter().rect_filled(r, 0, crate::ui::theme::CANVAS());
    timeline::grid(
        ui,
        canvas,
        &app.view.piano,
        &app.editor.project.time,
        app.view.step(),
    );
    let p = ui
        .painter()
        .with_clip_rect(canvas.intersect(ui.clip_rect()));
    let color = crate::ui::track_color::TrackColors::new(app.editor.current_track())
        .accent
        .gamma_multiply(0.55);
    if let Some(output) = app.synthesis.instruments.mixer.tracks.get(&app.editor.track) {
        let seconds = |pos| {
            app.editor.project.time.seconds_at(crate::model::ticks(
                timeline::beat_at(canvas, &app.view.piano, pos)))
        };
        for waveform in &output.waveforms {
            let mut px = x(app, canvas, waveform.start_seconds()).max(canvas.left());
            let end = x(app, canvas, waveform.end_seconds()).min(canvas.right());
            while px < end {
                if let Some((minimum, maximum)) = waveform.peak_range(seconds(px), seconds(px + 1.0)) {
                    let scale = canvas.height() * 1.5;
                    let top = (canvas.center().y - maximum * scale).clamp(canvas.top(), canvas.bottom());
                    let bottom = (canvas.center().y - minimum * scale).clamp(canvas.top(), canvas.bottom());
                    p.line_segment([pos2(px, top), pos2(px, bottom)], Stroke::new(1.0, color));
                }
                px += 1.0;
            }
        }
    }
    timeline::playhead_line(ui, canvas, &app.view.piano, app.editor.transport.position);
}
