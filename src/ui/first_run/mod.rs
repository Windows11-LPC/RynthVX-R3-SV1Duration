//! First-run setup: a step-by-step window shown until the user finishes it once.

mod apps;
mod confirm;
mod files;
mod pages;
mod widgets;

use crate::{
    app::{App, FileAction, first_run::Step},
    i18n::t,
};
use eframe::egui::*;
use std::path::PathBuf;
use widgets::primary_button;

const SIZE: Vec2 = vec2(720.0, 500.0);
const SIDEBAR_WIDTH: f32 = 184.0;
const STEP_HEIGHT: f32 = 34.0;
const MARK_SIZE: f32 = 20.0;

enum Action {
    /// Move to a step, asking first when something needed is missing.
    Go(Step),
    /// Move to a step after the user agreed to continue without something.
    Confirmed(Step),
    CloseConfirm,
    Skip,
    Finish(Option<FileAction>),
    AddAppFolder,
    AddPhonemeFolder,
    AddDurationModels,
    AddRoomPack,
    Reveal(PathBuf),
}

/// Renders first-run setup while `app.first_run` is set.
pub fn show(app: &mut App, ctx: &Context) {
    if app.error.is_some() || app.first_run.is_none() {
        return;
    }
    let before = app.preferences.clone();
    let action = dialog(app, ctx);
    if app.preferences != before {
        app.preferences.apply(ctx);
    }
    let Some(action) = action else {
        return;
    };
    match action {
        Action::Go(step) => app.go_to_setup_step(step, false, ctx),
        Action::Confirmed(step) => app.go_to_setup_step(step, true, ctx),
        Action::CloseConfirm => {
            if let Some(setup) = app.first_run.as_mut() {
                setup.confirm = None;
            }
        }
        Action::Skip => app.enter_setup_step(Step::Start),
        Action::Finish(file) => app.finish_first_run(file, ctx),
        Action::AddAppFolder => {
            if let Some(folder) = rfd::FileDialog::new().pick_folder()
                && let Some(setup) = app.first_run.as_mut()
            {
                setup.add_folder(folder);
            }
        }
        Action::AddPhonemeFolder => {
            if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                app.add_phoneme_folder(folder);
            }
        }
        Action::AddDurationModels => {
            if let Some(files) = rfd::FileDialog::new().add_filter(t("Duration models"), &["dnni"]).pick_files() {
                app.add_duration_models(files);
            }
        }
        Action::AddRoomPack => {
            if let Some(file) = rfd::FileDialog::new().add_filter(t("Room models"), &["drirpack"]).pick_file() {
                app.add_room_pack(&file);
            }
        }
        Action::Reveal(folder) => {
            let shown = std::fs::create_dir_all(&folder)
                .map_err(|error| format!("Cannot create {}: {error}", folder.display()))
                .and_then(|()| rynthvx::platform::open_in_file_manager(&folder));
            if let Err(error) = shown {
                app.error = Some(error);
            }
        }
    }
}

fn dialog(app: &mut App, ctx: &Context) -> Option<Action> {
    let setup = app.first_run.as_ref()?;
    let (step, reached, busy, confirm) = (setup.step, setup.reached, setup.busy(), setup.confirm);
    let mut action = None;
    let modal = Modal::new(Id::new("first-run-setup"))
        .frame(Frame::new().fill(crate::ui::theme::DIALOG()).corner_radius(6))
        .show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(SIZE, Sense::hover());
            let sidebar = Rect::from_min_size(rect.min, vec2(SIDEBAR_WIDTH, SIZE.y));
            let radius = CornerRadius { nw: 6, sw: 6, ne: 0, se: 0 };
            ui.painter().rect_filled(sidebar, radius, sidebar_fill());
            let mut nav_ui = ui.new_child(UiBuilder::new().max_rect(sidebar.shrink2(vec2(0.0, 18.0))));
            if let Some(target) = nav(&mut nav_ui, step, reached, busy) {
                action = Some(Action::Go(target));
            }

            let content = Rect::from_min_max(pos2(sidebar.max.x, rect.min.y), rect.max).shrink2(vec2(24.0, 22.0));
            let footer = Rect::from_min_max(pos2(content.min.x, content.max.y - 30.0), content.max);
            let body = Rect::from_min_max(content.min, pos2(content.max.x, footer.min.y - 16.0));
            let mut body_ui = ui.new_child(UiBuilder::new().max_rect(body).layout(Layout::top_down(Align::Min)));
            body_ui.set_clip_rect(body);
            if let Some(chosen) = page(app, &mut body_ui, step) {
                action = Some(chosen);
            }

            let mut footer_ui =
                ui.new_child(UiBuilder::new().max_rect(footer).layout(Layout::left_to_right(Align::Center)));
            if let Some(chosen) = footer_bar(&mut footer_ui, step, busy) {
                action = Some(chosen);
            }
        });

    if let Some(confirm) = confirm {
        if let Some(chosen) = confirm::show(app, ctx, confirm) {
            action = Some(chosen);
        }
    } else if !busy && modal.is_top_modal && !modal.any_popup_open
        && ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Enter))
    {
        action = Some(next(step));
    }
    action
}

fn page(app: &mut App, ui: &mut Ui, step: Step) -> Option<Action> {
    ui.spacing_mut().item_spacing.y = 4.0;
    ui.label(RichText::new(title(step)).size(17.0).strong());
    ui.add_space(6.0);
    match step {
        Step::Language => pages::language(app, ui),
        Step::Theme => pages::theme(app, ui),
        Step::Apps => apps::show(app, ui),
        Step::Files => files::show(app, ui),
        Step::Audio => pages::audio(app, ui),
        Step::Start => pages::start(app, ui),
    }
}

fn title(step: Step) -> &'static str {
    t(match step {
        Step::Language => "Choose a language",
        Step::Theme => "Choose a theme",
        other => other.label(),
    })
}

fn next(step: Step) -> Action {
    if step == Step::Start { Action::Finish(None) } else { Action::Go(step.next()) }
}

fn sidebar_fill() -> Color32 {
    crate::ui::theme::DIALOG().lerp_to_gamma(Color32::BLACK, 0.18)
}

/// The step list. Returns the step the user clicked.
fn nav(ui: &mut Ui, step: Step, reached: Step, busy: bool) -> Option<Step> {
    use crate::ui::theme::{BORDER, BUTTON_HOVER, DIALOG, MUTED, TEXT, accent};
    ui.spacing_mut().item_spacing.y = 0.0;
    ui.horizontal(|ui| {
        ui.add_space(18.0);
        ui.label(RichText::new(t("RynthVX setup")).strong().color(TEXT()));
    });
    ui.add_space(10.0);
    let accent = accent(ui);
    let mut clicked = None;
    for item in Step::ALL {
        let enabled = item <= reached && !busy;
        let sense = if enabled { Sense::click() } else { Sense::hover() };
        let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), STEP_HEIGHT), sense);
        let painter = ui.painter();
        if item == step {
            painter.rect_filled(rect, 0, DIALOG());
        } else if enabled && response.hovered() {
            painter.rect_filled(rect, 0, BUTTON_HOVER());
        }
        let mark = Rect::from_center_size(pos2(rect.min.x + 18.0 + MARK_SIZE / 2.0, rect.center().y), Vec2::splat(MARK_SIZE));
        if item < step {
            painter.circle_filled(mark.center(), MARK_SIZE / 2.0, crate::ui::theme::GREEN);
            widgets::check(painter, mark.shrink(3.0), Color32::from_rgb(232, 244, 214));
        } else {
            let ring = if item == step { accent } else { BORDER() };
            painter.circle_stroke(mark.center(), MARK_SIZE / 2.0 - 0.5, Stroke::new(1.0, ring));
            let color = if item == step { accent } else { MUTED() };
            painter.text(mark.center(), Align2::CENTER_CENTER, (item.index() + 1).to_string(), FontId::proportional(11.0), color);
        }
        let color = if item == step { TEXT() } else { MUTED() };
        painter.text(
            pos2(mark.max.x + 10.0, rect.center().y),
            Align2::LEFT_CENTER,
            t(item.label()),
            FontId::proportional(13.0),
            color,
        );
        if response.clicked() {
            clicked = Some(item);
        }
    }
    clicked.filter(|item| *item != step)
}

fn footer_bar(ui: &mut Ui, step: Step, busy: bool) -> Option<Action> {
    let mut action = None;
    ui.spacing_mut().item_spacing.x = 8.0;
    if step != Step::Start {
        let skip = Button::new(RichText::new(t("Skip setup")).color(crate::ui::theme::MUTED())).frame(false);
        if ui.add_enabled(!busy, skip).clicked() {
            action = Some(Action::Skip);
        }
    }
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        let label = t(if step == Step::Start { "Close" } else { "Next" });
        let size = widgets::button_size(ui, &[label, t("Back")]);
        if primary_button(ui, label, size, !busy).clicked() {
            action = Some(next(step));
        }
        if step != Step::Language && widgets::secondary_button(ui, t("Back"), size, !busy).clicked() {
            action = Some(Action::Go(step.previous()));
        }
        ui.label(
            RichText::new(crate::lformat!("Step {} of {}", step.index() + 1, Step::ALL.len()))
                .size(12.0)
                .color(crate::ui::theme::MUTED()),
        );
        if busy {
            ui.label(t("Copying files…"));
            ui.spinner();
        }
    });
    action
}

/// "Settings > `page`", naming where something can be changed later.
fn settings_location(page: &str) -> String {
    format!("{} > {}", t("Settings"), t(page))
}
