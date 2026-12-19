//! The extra files page: phoneme data, duration models and room models, and where each goes.

use super::{Action, widgets::{WARNING, divider, muted}};
use crate::{app::App, i18n::t, synthesis::{duration_models, install}};
use eframe::egui::*;
use std::path::PathBuf;

const MARK_SIZE: f32 = 20.0;

struct Row {
    name: &'static str,
    /// The found status, or `None` when the files are missing.
    found: Option<String>,
    note: &'static str,
    /// Where the files go, and the folder that shows them.
    place: Option<(PathBuf, PathBuf)>,
    button: &'static str,
    add: Action,
}

pub(super) fn show(app: &mut App, ui: &mut Ui) -> Option<Action> {
    let files = app.first_run.as_ref()?.files;
    let folder = |path: Result<PathBuf, String>| path.ok().map(|path| (path.clone(), path));
    let rows = [
        Row {
            name: "Phoneme data",
            found: files.phoneme_data.then(|| t("Found").to_owned()),
            note: "Required for voices to work. Add the clf-data2 and clf-data folders.",
            place: folder(install::phonemes_folder()),
            button: "Add folder…",
            add: Action::AddPhonemeFolder,
        },
        Row {
            name: "Duration models",
            found: (files.duration_models > 0).then(|| crate::lformat!("{} found", files.duration_models)),
            note: "Required for R3 voicebanks to work. Add the duration .dnni files.",
            place: folder(duration_models::directory()),
            button: "Add files…",
            add: Action::AddDurationModels,
        },
        Row {
            name: "Room models",
            found: files.room_models.then(|| t("Found").to_owned()),
            note: "Required for Inst instruments to work. Add rooms.drirpack.",
            place: install::room_pack()
                .ok()
                .and_then(|path| Some((path.clone(), path.parent()?.to_path_buf()))),
            button: "Add file…",
            add: Action::AddRoomPack,
        },
    ];
    ui.add_space(6.0);
    let mut action = None;
    for row in rows {
        divider(ui);
        ui.add_space(10.0);
        if let Some(chosen) = file_row(ui, row) {
            action = Some(chosen);
        }
        ui.add_space(10.0);
    }
    divider(ui);
    action
}

fn file_row(ui: &mut Ui, row: Row) -> Option<Action> {
    let mut action = None;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        mark(ui, row.found.is_some());
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.horizontal(|ui| {
                ui.label(RichText::new(t(row.name)).strong().color(crate::ui::theme::TEXT()));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| match &row.found {
                    Some(status) => {
                        ui.label(RichText::new(status).color(crate::ui::theme::MUTED()));
                    }
                    None => {
                        ui.label(RichText::new(t("Not found")).color(WARNING));
                    }
                });
            });
            if row.found.is_some() {
                return;
            }
            muted(ui, t(row.note));
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add(Button::new(t(row.button)).min_size(vec2(0.0, 28.0))).clicked() {
                        action = Some(row.add);
                    }
                    if let Some((path, folder)) = row.place
                        && place_chip(ui, &path).clicked()
                    {
                        action = Some(Action::Reveal(folder));
                    }
                });
            });
        });
    });
    action
}

fn mark(ui: &mut Ui, found: bool) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(MARK_SIZE), Sense::hover());
    let ink = Color32::from_rgb(27, 26, 28);
    if found {
        ui.painter().circle_filled(rect.center(), MARK_SIZE / 2.0, crate::ui::theme::GREEN);
        super::widgets::check(ui.painter(), rect.shrink(4.0), ink);
    } else {
        ui.painter().circle_filled(rect.center(), MARK_SIZE / 2.0, WARNING);
        ui.painter().text(rect.center(), Align2::CENTER_CENTER, "!", FontId::proportional(13.0), ink);
    }
}

/// The path where the files go; clicking it shows the folder.
fn place_chip(ui: &mut Ui, path: &std::path::Path) -> Response {
    let text = RichText::new(path.display().to_string()).monospace().size(12.0);
    let response = Frame::new()
        .fill(crate::ui::theme::CANVAS())
        .stroke(Stroke::new(1.0, crate::ui::theme::BORDER()))
        .corner_radius(4)
        .inner_margin(Margin::symmetric(8, 4))
        .show(ui, |ui| {
            ui.set_width(ui.available_width() - 16.0);
            ui.add(Label::new(text).truncate().sense(Sense::click()))
        })
        .inner;
    response.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(t("Show in folder"))
}
