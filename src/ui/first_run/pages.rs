//! The language, theme, audio and get started pages, built from the matching settings.

use super::{Action, settings_location, widgets::muted};
use crate::{
    app::{App, FileAction},
    i18n::t,
    ui::{icons::Icon, settings},
};
use eframe::egui::*;

const CARD_HEIGHT: f32 = 58.0;

pub(super) fn language(app: &mut App, ui: &mut Ui) -> Option<Action> {
    ui.add_space(8.0);
    settings::language_row(app, ui);
    settings::scaling_row(app, ui);
    None
}

pub(super) fn theme(app: &mut App, ui: &mut Ui) -> Option<Action> {
    muted(ui, crate::lformat!("You can switch themes or make your own later in {}.", settings_location("Theme")));
    ui.add_space(10.0);
    settings::appearance::preset_grid(app, ui);
    None
}

pub(super) fn audio(app: &mut App, ui: &mut Ui) -> Option<Action> {
    muted(ui, crate::lformat!("You can change these later in {}.", settings_location("Audio & MIDI")));
    ui.add_space(8.0);
    settings::device_rows(app, ui);
    settings::default_track_row(app, ui);
    None
}

pub(super) fn start(app: &mut App, ui: &mut Ui) -> Option<Action> {
    ui.label(t("Setup is done. Choose how you want to begin."));
    ui.add_space(10.0);
    let new_detail = if app.preferences.default_instrument_track {
        "Opens an empty project with an instrument track."
    } else {
        "Opens an empty project with a voice track."
    };
    let cards = [
        (Icon::Plus, "Start a new project", new_detail, FileAction::New),
        (Icon::Folder, "Open a project…", "RynthVX (.rvp) and Synthesizer V Studio (.svp) projects.", FileAction::Open),
        (
            Icon::Swap,
            "Import a project or MIDI file…",
            "Instrument X, VOCALOID, UTAU, MusicXML, MIDI and other formats are converted into a new project.",
            FileAction::ImportMidi,
        ),
    ];
    let mut action = None;
    for (icon, title, detail, file) in cards {
        if card(ui, icon, t(title), t(detail)).clicked() {
            action = Some(Action::Finish(Some(file)));
        }
        ui.add_space(4.0);
    }
    action
}

/// A full-width button in the app's normal button colors, with an icon and a detail line.
fn card(ui: &mut Ui, icon: Icon, title: &str, detail: &str) -> Response {
    use crate::ui::theme::{BUTTON, BUTTON_HOVER, CONTROL_RADIUS, ICON_TOOL, MUTED, TEXT};
    let width = ui.available_width();
    let text_width = width - 56.0;
    let title = ui.painter().layout(title.to_owned(), FontId::proportional(13.0), TEXT(), text_width);
    let detail = ui.painter().layout(detail.to_owned(), FontId::proportional(12.0), MUTED(), text_width);
    let height = (title.size().y + detail.size().y + 24.0).max(CARD_HEIGHT);
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    let fill = if response.hovered() { BUTTON_HOVER() } else { BUTTON() };
    ui.painter().rect_filled(rect, CONTROL_RADIUS, fill);
    let icon_rect = Rect::from_center_size(pos2(rect.min.x + 24.0, rect.center().y), Vec2::splat(18.0));
    icon.paint(ui, icon_rect, ICON_TOOL());
    let top = rect.center().y - (title.size().y + 2.0 + detail.size().y) / 2.0;
    let left = rect.min.x + 46.0;
    let title_height = title.size().y;
    ui.painter().galley(pos2(left, top), title, TEXT());
    ui.painter().galley(pos2(left, top + title_height + 2.0), detail, MUTED());
    response
}
