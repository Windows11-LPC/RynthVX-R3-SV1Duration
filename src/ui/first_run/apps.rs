//! The voices and instruments page: the official apps RynthVX found or the user added.

use super::{
    Action,
    widgets::{ROW_INDENT, add_row, divider, folder_field, muted, status_mark, warning_box, warning_text},
};
use crate::{
    app::{App, first_run::{AppChoice, FirstRun}},
    i18n::t,
    synthesis::install::apps::Family,
};
use eframe::egui::*;

/// Height kept below the app list for the placement choice.
const PLACEMENT_HEIGHT: f32 = 64.0;
const COPY_NOTE_HEIGHT: f32 = 36.0;
const REJECTED_HEIGHT: f32 = 22.0;
const MIN_LIST_HEIGHT: f32 = 120.0;

const LIST_MARGIN: i8 = 10;

enum Status {
    Count(usize),
    Present(bool),
}

pub(super) fn show(app: &mut App, ui: &mut Ui) -> Option<Action> {
    let setup = app.first_run.as_mut()?;
    for error in &setup.duration_detection_errors {
        ui.colored_label(Color32::LIGHT_RED, crate::i18n::message(error));
    }
    if setup.apps.is_empty() {
        return none_found(ui, setup);
    }
    ui.add(Label::new(t(
        "RynthVX found these apps on this computer. Select the apps whose voices and instruments you want to use in RynthVX.",
    )).wrap());
    ui.add_space(8.0);
    let mut action = None;
    let busy = setup.busy();
    ui.add_enabled_ui(!busy, |ui| {
        let reserved = PLACEMENT_HEIGHT
            + if setup.copy { COPY_NOTE_HEIGHT } else { 0.0 }
            + if setup.rejected_folder.is_some() { REJECTED_HEIGHT } else { 0.0 };
        let list_height = (ui.available_height() - reserved - 2.0 * LIST_MARGIN as f32).max(MIN_LIST_HEIGHT);
        let duration_models = setup.files.duration_models;
        Frame::new()
            .fill(crate::ui::theme::PANEL())
            .stroke(Stroke::new(1.0, crate::ui::theme::BORDER()))
            .corner_radius(3)
            .inner_margin(LIST_MARGIN)
            .show(ui, |ui| {
                ScrollArea::vertical()
                    .id_salt("first-run-apps")
                    .max_height(list_height)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        for (index, choice) in setup.apps.iter_mut().enumerate() {
                            if index > 0 {
                                divider(ui);
                            }
                            app_section(ui, choice, duration_models);
                        }
                        if add_row(ui, t("Add an app from another folder…")).clicked() {
                            action = Some(Action::AddAppFolder);
                        }
                    });
            });
        rejected(ui, setup);
        ui.add_space(8.0);
        placement(ui, setup);
    });
    action
}

/// The page when no official app was found: a warning and a field to choose the install folder.
fn none_found(ui: &mut Ui, setup: &FirstRun) -> Option<Action> {
    ui.add(Label::new(t("RynthVX didn't find any official apps on this computer.")).wrap());
    ui.add_space(8.0);
    warning_box(ui, t("RynthVX won't work properly without the official apps installed."));
    ui.add_space(14.0);
    ui.label(RichText::new(t("Installed them somewhere else?")).color(crate::ui::theme::TEXT()));
    ui.add_space(2.0);
    let picked = folder_field(ui, setup.rejected_folder.as_deref(), setup.rejected_folder.is_some()).clicked();
    if setup.rejected_folder.is_some() {
        warning_text(ui, t("No official app was found in this folder."));
    }
    picked.then_some(Action::AddAppFolder)
}

fn rejected(ui: &mut Ui, setup: &FirstRun) {
    if let Some(folder) = &setup.rejected_folder {
        warning_text(ui, crate::lformat!("No official app was found in {}.", folder.display()));
    }
}

fn app_section(ui: &mut Ui, choice: &mut AppChoice, duration_models: usize) {
    ui.add_space(6.0);
    ui.checkbox(&mut choice.selected, RichText::new(&choice.app.name).size(14.0).strong());
    if choice.custom {
        ui.horizontal(|ui| {
            ui.add_space(ROW_INDENT);
            ui.add(
                Label::new(
                    RichText::new(choice.app.install.display().to_string())
                        .monospace()
                        .size(12.0)
                        .color(crate::ui::theme::MUTED()),
                )
                .truncate(),
            );
        });
    }
    ui.add_space(4.0);
    let app = &choice.app;
    match app.family {
        Family::Studio2 => {
            status_row(ui, t("Voices"), Status::Count(app.items.len()));
            status_row(ui, t("Phoneme data"), Status::Present(app.phoneme_data.is_some()));
            status_row(ui, t("Duration models"), Status::Count(duration_models));
        }
        Family::Studio1 => {
            status_row(ui, t("Voices"), Status::Count(app.items.len()));
            status_row(ui, t("Phoneme data"), Status::Present(app.phoneme_data.is_some()));
        }
        Family::InstrumentX => {
            status_row(ui, t("Instruments"), Status::Count(app.items.len()));
            status_row(ui, t("Room models"), Status::Present(app.room_pack.is_some()));
        }
    }
    ui.add_space(8.0);
}

fn status_row(ui: &mut Ui, label: &str, status: Status) {
    let (text, found) = match status {
        Status::Count(0) | Status::Present(false) => (t("None found").to_owned(), false),
        Status::Count(count) => (crate::lformat!("{} found", count), true),
        Status::Present(true) => (t("Found").to_owned(), true),
    };
    ui.horizontal(|ui| {
        ui.add_space(ROW_INDENT);
        ui.label(RichText::new(label).color(crate::ui::theme::MUTED()));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            status_mark(ui, found);
            let color = if found { crate::ui::theme::TEXT() } else { super::widgets::WARNING };
            ui.label(RichText::new(text).color(color));
        });
    });
}

fn placement(ui: &mut Ui, setup: &mut FirstRun) {
    let copy_size = size_label(setup.selected_bytes());
    ui.radio_value(&mut setup.copy, false, t("Read them from their current folders"));
    ui.radio_value(&mut setup.copy, true, crate::lformat!("Copy them into RynthVX ({})", copy_size));
    if setup.copy {
        muted(ui, t("Use this if you plan to uninstall those apps. Anything you install in them afterwards isn't copied."));
    }
}

fn size_label(bytes: u64) -> String {
    const MEGABYTE: f64 = 1024.0 * 1024.0;
    const GIGABYTE: f64 = MEGABYTE * 1024.0;
    let bytes = bytes as f64;
    if bytes >= GIGABYTE {
        format!("{:.1} GB", bytes / GIGABYTE)
    } else {
        format!("{:.0} MB", (bytes / MEGABYTE).ceil())
    }
}
