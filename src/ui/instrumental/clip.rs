use super::AudioDrag;
use crate::{
    app::App,
    model::*,
    ui::{theme::*, timeline::*, track_color::TrackColors},
};
use eframe::egui::*;

pub fn show(app: &mut App, ui: &mut Ui, body: Rect, track: &Track) {
    let row = ui.interact(body, Id::new(("audio-row", track.id)), Sense::click());
    row.context_menu(|ui| {
        if ui.button(crate::i18n::t("Import / Replace Audio...")).clicked() {
            ui.close();
            app.import_audio(Some(track.id), ui.ctx());
        }
    });
    let Some(clip) = track.audio_clip() else {
        let response = ui.interact(body, Id::new(("empty-audio", track.id)), Sense::click());
        let loading = app
            .audio_import
            .as_ref()
            .is_some_and(|import| import.track == track.id);
        ui.painter().text(
            body.left_center() + vec2(12.0, 0.0),
            Align2::LEFT_CENTER,
            if loading {
                crate::i18n::t("Importing audio...")
            } else {
                crate::i18n::t("Double-click to import instrumental audio...")
            },
            FontId::proportional(12.0),
            MUTED(),
        );
        if response.double_clicked() {
            app.import_audio(Some(track.id), ui.ctx());
        }
        response.context_menu(|ui| {
            if ui.button(crate::i18n::t("Import Audio...")).clicked() {
                ui.close();
                app.import_audio(Some(track.id), ui.ctx());
            }
        });
        return;
    };
    let time = &app.editor.project.time;
    let (visible_begin, visible_end) = track.audio_window().unwrap();
    let x = |seconds| {
        x_at(
            body,
            &app.view.arrangement,
            beats(time.position_at(seconds)),
        )
    };
    let region = Rect::from_min_max(
        pos2(x(visible_begin), body.top() + 1.0),
        pos2(x(visible_end), body.bottom() - 1.0),
    );
    let visible = region.intersect(body).intersect(ui.clip_rect());
    if !visible.is_positive() {
        return;
    }
    let colors = TrackColors::new(track);
    let fill = colors.note;
    let painter = ui.painter().with_clip_rect(body.intersect(ui.clip_rect()));
    painter.rect_filled(region, 3, fill);
    let painter = painter.with_clip_rect(visible);
    let error = app.synthesis.instrumentals.error(&clip.path);
    let asset = app.synthesis.instrumentals.asset(&clip.path);
    let title = if error.is_some() {
        crate::lformat!("{} · failed to load", clip.name())
    } else if asset.is_none() {
        crate::lformat!("{} · loading...", clip.name())
    } else {
        clip.name().to_owned()
    };
    painter.text(
        pos2(region.left() + 6.0, region.top() + 4.0),
        Align2::LEFT_TOP,
        title,
        FontId::proportional(11.0),
        Color32::WHITE,
    );
    if let Some(asset) = asset {
        let height = (region.height() - 21.0) / asset.waveforms.len() as f32;
        let pixel = ui.ctx().pixels_per_point().recip();
        for (channel, wave) in asset.waveforms.iter().enumerate() {
            let center = region.top() + 20.0 + height * (channel as f32 + 0.5);
            let mut mesh = Mesh::default();
            for column in 0..(visible.width() / pixel).ceil() as usize {
                let left = visible.left() + column as f32 * pixel;
                let right = (left + pixel).min(visible.right());
                let seconds = |x| {
                    time.seconds_at(ticks(beat_at(body, &app.view.arrangement, x)))
                        - clip.onset_seconds
                };
                if let Some((min, max)) = wave.peak_range(seconds(left), seconds(right)) {
                    let top = center - max.clamp(-1.0, 1.0) * height * 0.46;
                    let bottom = center - min.clamp(-1.0, 1.0) * height * 0.46;
                    mesh.add_colored_rect(
                        Rect::from_min_max(
                            pos2(left, top),
                            pos2(right, bottom.max(top + pixel * 0.4)),
                        ),
                        colors.highlight,
                    );
                }
            }
            painter.add(Shape::mesh(mesh));
        }
    }
    let hover = error.map_or_else(
        || {
            crate::lformat!(
                "{}\n{:.2} seconds · Drag to reposition; double-click to replace audio",
                clip.path.display(),
                clip.duration_seconds
            )
        },
        crate::i18n::message,
    );
    let kind_at = |pointer: Pos2| {
        if (pointer.x - region.left()).abs() < 6.0 {
            crate::editor::GroupEdit::Left
        } else if (pointer.x - region.right()).abs() < 6.0 {
            crate::editor::GroupEdit::Right
        } else {
            crate::editor::GroupEdit::Move
        }
    };
    let cursor = ui.input(|input| input.pointer.hover_pos()).map_or(CursorIcon::Grab, |pointer| {
        match kind_at(pointer) {
            crate::editor::GroupEdit::Move => CursorIcon::Grab,
            _ => CursorIcon::ResizeHorizontal,
        }
    });
    let response = ui
        .interact(
            visible,
            Id::new(("audio-clip", track.id)),
            Sense::click_and_drag(),
        )
        .on_hover_cursor(cursor)
        .on_hover_text(hover);
    if response.clicked() || response.secondary_clicked() {
        app.commit_lyric();
        app.editor.select_group_clipboard(track.id,track.main_ref.id,ui.input(|i|i.modifiers.command));
    }
    if response.double_clicked() {
        app.import_audio(Some(track.id), ui.ctx());
    }
    if response.drag_started_by(PointerButton::Primary)
        && let Some(pointer) = ui.input(|i| i.pointer.press_origin())
    {
        app.commit_lyric();
        let kind = kind_at(pointer);
        let anchor = match kind {
            crate::editor::GroupEdit::Move => clip.onset_seconds,
            crate::editor::GroupEdit::Left => visible_begin,
            crate::editor::GroupEdit::Right => visible_end,
        };
        app.editor.begin(match kind {
            crate::editor::GroupEdit::Move => crate::i18n::t("Move Instrumental Audio"),
            _ => crate::i18n::t("Adjust Note Group Range"),
        });
        app.audio_drag = Some(AudioDrag {
            track: track.id,
            pointer_x: pointer.x,
            beat: beats(app.editor.project.time.position_at(anchor)),
            beat_width: app.view.arrangement.beat_width,
            kind,
        });
    }
    response.context_menu(|ui| {
        if ui.button(crate::i18n::t("Replace Audio...")).clicked() {
            ui.close();
            app.import_audio(Some(track.id), ui.ctx());
        }
        if ui.button(crate::i18n::t("Reload Audio")).clicked() {
            app.reload_audio(track.id, ui.ctx());
            ui.close();
        }
        if ui.button(crate::i18n::t("Go to Project Start")).clicked() {
            app.editor.begin(crate::i18n::t("Move Instrumental Audio"));
            app.editor.move_audio_clip(track.id, 0.0);
            app.editor.finish();
            ui.close();
        }
        if ui.button(crate::i18n::t("Remove Audio")).clicked() {
            app.editor.set_audio_clip(track.id, None);
            ui.close();
        }
        ui.separator();
        if ui
            .add_enabled(
                !app.editor.is_editing(),
                Button::new(crate::i18n::t("Extract Notes from Audio...")),
            )
            .clicked()
        {
            app.open_extract_notes(track.id, ui.ctx());
            ui.close();
        }
        if ui
            .add_enabled(
                !app.editor.is_editing(),
                Button::new(crate::i18n::t("Detect Tempo")),
            )
            .clicked()
        {
            app.detect_track_tempo(track.id, ui.ctx());
            ui.close();
        }
        if !clip.alternative_bpms.is_empty() {
            ui.separator();
            ui.label(
                eframe::egui::RichText::new(crate::i18n::t("Detected Tempo"))
                    .small()
                    .weak(),
            );
            for &alt_bpm in &clip.alternative_bpms {
                let selected = clip.bpm > 0.0 && (alt_bpm - clip.bpm).abs() < 0.01;
                if ui
                    .add_enabled(
                        !app.editor.is_editing(),
                        eframe::egui::Button::selectable(selected, format!("{alt_bpm:.2} BPM")),
                    )
                    .clicked()
                {
                    app.select_detected_tempo(track.id, alt_bpm);
                    ui.close();
                }
            }
            if clip.bpm > 0.0
                && ui
                    .add_enabled(
                        !app.editor.is_editing(),
                        eframe::egui::Button::new(format!(
                            "{} ({:.2} BPM)",
                            crate::i18n::t("Apply to Project Tempo"),
                            clip.bpm
                        )),
                    )
                    .clicked()
            {
                app.apply_tempo_to_project(clip.bpm);
                ui.close();
            }
        }
    });
}
