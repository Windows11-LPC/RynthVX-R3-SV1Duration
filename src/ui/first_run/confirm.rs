//! The question shown before setup moves on without official apps or extra files.

use super::{Action, settings_location, widgets::{WARNING, button_size, primary_button, secondary_button}};
use crate::{
    app::{App, first_run::Confirm},
    i18n::t,
};
use eframe::egui::*;

const WIDTH: f32 = 400.0;

pub(super) fn show(app: &App, ctx: &Context, confirm: Confirm) -> Option<Action> {
    let setup = app.first_run.as_ref()?;
    let files = setup.files;
    let (title, lines, footnote) = match confirm {
        Confirm::NoApps => (
            t("Continue without official apps?"),
            vec![crate::lformat!(
                "RynthVX won't work properly without the official apps. You can add them manually later in {}.",
                settings_location("Resources")
            )],
            None,
        ),
        Confirm::MissingFiles => {
            let lines = [
                (!files.phoneme_data).then_some("Voices won't work without phoneme data."),
                (files.duration_models == 0).then_some("R3 voicebanks will fail to load without duration models."),
                (!files.room_models).then_some("Inst instruments won't work without room models."),
            ];
            (
                t("Continue without these files?"),
                lines.into_iter().flatten().map(|line| t(line).to_owned()).collect(),
                Some(crate::lformat!("You can add them later in {}.", settings_location("Resources"))),
            )
        }
    };
    let next = setup.step.next();
    let mut action = None;
    let modal = Modal::new(Id::new("first-run-confirm"))
        .frame(
            Frame::new()
                .fill(crate::ui::theme::DIALOG())
                .stroke(Stroke::new(1.0, crate::ui::theme::DIALOG_BORDER()))
                .corner_radius(8)
                .inner_margin(Margin::symmetric(22, 20)),
        )
        .show(ctx, |ui| {
            ui.set_width(WIDTH);
            ui.spacing_mut().item_spacing.y = 10.0;
            ui.label(RichText::new(title).size(15.0).strong());
            for line in &lines {
                ui.horizontal_top(|ui| {
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                    crate::ui::icons::Icon::Warning.paint(ui, rect, WARNING);
                    ui.add(Label::new(RichText::new(line).color(WARNING)).wrap());
                });
            }
            if let Some(footnote) = &footnote {
                ui.add(Label::new(footnote).wrap());
            }
            ui.add_space(4.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let size = button_size(ui, &[t("Continue anyway"), t("Go back")]);
                if primary_button(ui, t("Continue anyway"), size, true).clicked() {
                    action = Some(Action::Confirmed(next));
                }
                if secondary_button(ui, t("Go back"), size, true).clicked() {
                    action = Some(Action::CloseConfirm);
                }
            });
        });
    if action.is_none() && modal.should_close() {
        action = Some(Action::CloseConfirm);
    }
    action
}
