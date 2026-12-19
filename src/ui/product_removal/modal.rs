use super::Request;
use crate::ui::{prompt, theme::*};
use eframe::egui::*;

/// Width of the prompt's content column, matching the app's confirmation prompts.
const BODY_WIDTH: f32 = 420.0 - 88.0;

/// The confirmation dialog, laid out like the app's other confirmation prompts.
/// With several installed versions it asks which one to delete, or all of them;
/// the folders themselves are not listed.
/// Returns `Some(true)` to delete, `Some(false)` to cancel.
pub(super) fn show(ctx: &Context, request: &mut Request) -> Option<bool> {
    let mut answer = None;
    let response = Modal::new(Id::new("delete-product")).frame(prompt::prompt_frame()).show(ctx, |ui| {
        let body = Frame::NONE.inner_margin(prompt::PROMPT_MARGIN).show(ui, |ui| {
            ui.set_width(BODY_WIDTH);
            ui.spacing_mut().item_spacing.y = 8.0;
            ui.label(RichText::new(request.kind.title()).font(prompt::prompt_title_font()).color(TEXT()));
            let name = &request.name;
            let several = request.labels.len() > 1;
            let message = if several {
                crate::lformat!("Which version of {name} do you want to delete? Deleted versions are moved to the Trash.")
            } else {
                crate::lformat!("Are you sure you want to delete {name}? It will be moved to the Trash.")
            };
            ui.add(Label::new(RichText::new(message).size(12.0).color(MUTED())).wrap());
            if several {
                ui.add_space(4.0);
                ui.spacing_mut().item_spacing.y = 4.0;
                let mut choice = request.choice;
                for (index, label) in request.labels.iter().enumerate() {
                    ui.radio_value(&mut choice, index, label);
                }
                ui.radio_value(&mut choice, request.labels.len(), crate::i18n::t("All Versions"));
                if choice != request.choice {
                    request.choose(choice);
                }
            }
            if let Err(error) = &request.targets {
                ui.add_space(4.0);
                crate::ui::resource_manager::error_label(ui, error.as_str());
            }
            ui.add_space(16.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let font = prompt::prompt_button_font();
                let delete = Button::new(RichText::new(crate::i18n::t("Delete")).font(font.clone()).color(prompt::DESTRUCTIVE))
                    .corner_radius(4);
                if prompt::action_button(ui, delete, vec2(100.0, 32.0), request.targets.is_ok(), BUTTON()).clicked() {
                    answer = Some(true);
                }
                let cancel = Button::new(RichText::new(crate::i18n::t("Cancel")).font(font).color(TEXT())).corner_radius(4);
                if prompt::action_button(ui, cancel, vec2(100.0, 32.0), true, BUTTON()).clicked() {
                    answer = Some(false);
                }
            });
        });
        prompt::question_rail(ui, body.response.rect);
    });
    if answer.is_none()
        && response.is_top_modal
        && !response.any_popup_open
        && ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape))
    {
        answer = Some(false);
    }
    answer
}
