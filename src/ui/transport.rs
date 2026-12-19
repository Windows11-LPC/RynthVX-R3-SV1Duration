mod toggle;
mod follow_groups;
mod keyboard;
pub(crate) use follow_groups::follow_note_groups;
pub mod seek_measure;
pub use keyboard::shortcuts;

use super::{
    child,
    control_hints::{hint, hint_with_shortcut},
    icons::{Icon, IconButton},
    theme::*,
};
use crate::app::App;
use eframe::{egui::*, emath::GuiRounding};

const GROUP_GAP: f32 = 2.0;

pub fn show(app: &mut App, ui: &mut Ui) {
    let rect = ui.max_rect();
    let w = transport_width();
    let left = (rect.center().x - w * 0.5).round_to_pixels(ui.pixels_per_point());
    let top = (rect.center().y - 16.0).round_to_pixels(ui.pixels_per_point());
    let controls = Rect::from_min_size(pos2(left, top), vec2(w, 30.0));
    let mut bar = child(ui, controls, "transport-buttons");
    bar.horizontal_centered(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let button = |icon, label| {
            IconButton::new(icon, label)
                .size(vec2(32.0, 30.0))
                .icon_size(21.0)
        };
        let transport = &mut app.editor.transport;
        if ui
            .add(button(
                if transport.playing {
                    Icon::Pause
                } else {
                    Icon::Play
                },
                crate::i18n::t("Play / Pause (Space)"),
            ))
            .clicked()
        {
            app.stop_midi_recording(true);
            if !app.plugin_requests_host_play_toggle() {
                app.editor.transport.toggle();
            }
        }
        if ui
            .add(button(Icon::Stop, crate::i18n::t("Stop (Ctrl+Space)")))
            .on_hover_text(crate::ui::chrome::shortcut_text("Ctrl+Space"))
            .clicked()
        {
            app.stop_midi_recording(true);
            if app.is_host_transport_linked() {
                app.host.push_command(crate::plugin::HostCommand::RequestHostPlayback(false));
            }
            app.editor.transport.stop();
        }
        let recording = app.recording.active();
        let record_label = crate::i18n::t(if app.editor.current_track().is_instrument() {
            "Record MIDI (*)"
        } else {
            "Record MIDI (R)"
        });
        if ui.add_enabled(
            !app.recording.has_dialog() && (recording || !app.editor.current_track().is_instrumental()),
            button(Icon::Record, record_label).selected(recording),
        ).clicked() {
            app.toggle_midi_recording();
        }
        if ui.add(button(Icon::Rewind, crate::i18n::t("Seek to the Beginning"))).clicked() {
            app.editor.transport.position = 0;
            app.plugin_seek_to(0.0);
        }
        if ui.add(button(Icon::Forward, crate::i18n::t("Seek to the End"))).clicked() {
            let end_pos = app.editor.project.end();
            app.editor.transport.position = end_pos;
            let secs = app.editor.project.time.seconds_at(end_pos);
            app.plugin_seek_to(secs);
        }
        if ui
            .add(
                button(Icon::Loop, crate::i18n::t("Show Loop Markers / Loop Playback"))
                    .control_hint(hint_with_shortcut(
                        "Loop Mode",
                        "Alt+L",
                        "Turn on/off the loop region for playback.",
                    ))
                    .selected(app.editor.transport.looping)
                    .background(BACKGROUND()),
            )
            .clicked()
        {
            app.editor.transport.looping = !app.editor.transport.looping;
            app.preferences.looping = app.editor.transport.looping;
            app.plugin_set_loop(app.editor.transport.looping);
        }
        let transport = &mut app.editor.transport;
        ui.add_space(22.0);
        let position = transport.position;
        let time = &app.editor.project.time;
        let meter = time.meter_at(time.bar_at(position).0);
        let meter_index = meter.index;
        let tempo_locked = app.host.effective_sync_tempo_with_host();
        let meter_response = meter_tempo_display(
            ui,
            !tempo_locked,
            &format!("{}/{}", meter.numerator, meter.denominator),
            46.0,
            left_corners(),
        );
        if meter_response
            .on_hover_text(crate::i18n::t("Edit Current Time Signature"))
            .on_disabled_hover_text(crate::i18n::t("Synchronized with host tempo"))
            .clicked()
        {
            super::time_edit::open(app, super::time_edit::Target::Meter(meter_index));
        }
        group_gap(ui);
        if app.bpm_edit.is_some() && !tempo_locked {
            super::tempo_input::show(app, ui);
        } else if meter_tempo_display(
            ui,
            !tempo_locked,
            &format!("{:.2}", app.editor.project.time.bpm_at(position)),
            super::tempo_input::WIDTH,
            CornerRadius::ZERO,
        )
        .on_hover_text(crate::i18n::t("Edit Current Tempo"))
        .on_disabled_hover_text(crate::i18n::t("Synchronized with host tempo"))
        .clicked()
        {
            super::tempo_input::open(app, position, ui.ctx());
        }
        group_gap(ui);
        let metronome = app.synthesis.metronome_enabled();
        if toggle::show(
            ui,
            Icon::Metronome,
            crate::i18n::t("Metronome"),
            metronome,
            38.0,
            21.0,
            true,
            Some(hint_with_shortcut(
                "Metronome",
                "Alt+M",
                "Turn on/off a metronome sound that will play at every beat.",
            )),
        )
        .clicked()
        {
            app.synthesis.set_metronome(!metronome);
            app.preferences.metronome = !metronome;
        }
        ui.add_space(16.0);
        let seconds = app.editor.project.time.seconds_at(position).max(0.0);
        display(
            ui,
            &format!(
                "{:02}:{:02}:{:02}",
                (seconds / 60.0) as u64,
                seconds as u64 % 60,
                (seconds.fract() * 100.0) as u64
            ),
            92.0,
            left_corners(),
        );
        group_gap(ui);
        if toggle::show(
            ui,
            Icon::Return,
            crate::i18n::t("Return to Playback Start on Pause"),
            app.editor.transport.return_on_pause,
            34.0,
            20.0,
            false,
            Some(hint(
                "Reset Playhead When Pausing",
                "Turn this on to return the playhead to its original position when pausing the playback.",
            )),
        )
        .clicked()
        {
            app.editor.transport.return_on_pause = !app.editor.transport.return_on_pause;
            app.preferences.return_on_pause = app.editor.transport.return_on_pause;
        }
        group_gap(ui);
        let follow = toggle::show(
            ui,
            Icon::FollowPlayhead,
            crate::i18n::t("Follow Playhead"),
            app.preferences.follow_playhead,
            34.0,
            20.0,
            true,
            None,
        );
        if follow.clicked() {
            app.preferences.follow_playhead = !app.preferences.follow_playhead;
        }
        follow.context_menu(|ui| {
            ui.checkbox(
                &mut app.preferences.follow_playhead_continuous,
                crate::i18n::t("Continuous Scrolling"),
            );
            ui.checkbox(
                &mut app.preferences.follow_note_groups,
                crate::i18n::t("Follow Note Groups"),
            );
        });
    });
    Icon::Brand.paint(
        ui,
        Rect::from_center_size(pos2(rect.right() - 23.0, rect.center().y), vec2(27.0, 27.0)),
        Color32::WHITE,
    );
}

fn transport_width() -> f32 {
    let playback_buttons = 6.0 * 32.0;
    let meter_and_tempo = 46.0 + GROUP_GAP + super::tempo_input::WIDTH + GROUP_GAP + 38.0;
    let clock_and_follow = 92.0 + GROUP_GAP + 34.0 + GROUP_GAP + 34.0;
    playback_buttons + 22.0 + meter_and_tempo + 16.0 + clock_and_follow
}
/// Starts the next pill a whole number of physical pixels after the previous one, so every
/// gap renders at the same width instead of rounding to different sizes.
fn group_gap(ui: &mut Ui) {
    let ppp = ui.pixels_per_point();
    let x = ui.cursor().min.x;
    let edge = (x * ppp).round() / ppp;
    let gap = (GROUP_GAP * ppp).floor().max(1.0) / ppp;
    ui.add_space(edge + gap - x);
}
fn left_corners() -> CornerRadius {
    CornerRadius { nw: 3, sw: 3, ne: 0, se: 0 }
}

fn meter_tempo_display(
    ui: &mut Ui,
    enabled: bool,
    text: &str,
    width: f32,
    corners: CornerRadius,
) -> Response {
    ui.scope_builder(
        UiBuilder::new().layout(Layout::left_to_right(Align::Center)),
        |ui| {
            if !enabled {
                ui.disable();
            }
            display(ui, text, width, corners)
        },
    )
    .inner
}

fn display(ui: &mut Ui, text: &str, width: f32, corners: CornerRadius) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(width, 28.0), Sense::click());
    ui.painter().rect_filled(rect, corners, PANEL());
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        FontId::new(18.0, FontFamily::Name("Transport".into())),
        Color32::from_rgb(155, 152, 163),
    );
    response
}
