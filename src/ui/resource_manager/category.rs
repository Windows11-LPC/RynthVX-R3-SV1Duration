use crate::{app::App, ui::theme};
use eframe::egui::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Category {
    Voices,
    Instruments,
}

impl Category {
    fn label(self) -> &'static str {
        crate::i18n::t(match self {
            Self::Voices => "Voices",
            Self::Instruments => "Instruments",
        })
    }
}

pub fn dialogs(app: &mut App, ctx: &Context) {
    if app.voice_manager || app.instrument_manager {
        let close = super::dialog(
            ctx,
            "product-manager",
            app,
            |app, ui, rect| {
                let action = super::header(ui, rect, crate::i18n::t("Close Product Manager"));
                if action.resources {
                    crate::ui::settings::open_resources(app, ui.ctx());
                }
                action.close || action.resources
            },
            |app, ui| {
                if app.instrument_manager {
                    crate::ui::instruments::manager_content(app, ui);
                } else {
                    crate::ui::voice_library::manager_content(app, ui);
                }
            },
        );
        if close {
            app.voice_manager = false;
            app.instrument_manager = false;
        }
    }
    crate::ui::voice_library::dialogs(app, ctx);
    crate::ui::product_removal::dialog(app, ctx);
}

pub fn search_products(
    app: &mut App,
    ui: &mut Ui,
    query: &mut String,
    width: f32,
    category: Category,
) {
    let selector_width = [Category::Voices, Category::Instruments]
        .map(|value| {
            ui.painter()
                .layout_no_wrap(
                    value.label().to_owned(),
                    FontId::proportional(12.0),
                    Color32::WHITE,
                )
                .size()
                .x
        })
        .into_iter()
        .fold(0.0, f32::max)
        + 36.0;
    let selector_width = selector_width.min(width * 0.5);
    ui.allocate_ui_with_layout(
        vec2(width, 36.0),
        Layout::left_to_right(Align::Center),
        |ui| {
            let search_width = (width - selector_width - ui.spacing().item_spacing.x).max(0.0);
            let hint = crate::i18n::t(match category {
                Category::Voices => "Search Voices",
                Category::Instruments => "Search Instruments",
            });
            super::search(ui, query, search_width, hint);
            let mut selected = category;
            theme::dropdown("product-manager-category")
                .width(selector_width)
                .selected_text(category.label())
                .truncate()
                .show_ui(ui, |ui| {
                    for value in [Category::Voices, Category::Instruments] {
                        ui.selectable_value(&mut selected, value, value.label());
                    }
                });
            if selected != category {
                app.voice_manager = selected == Category::Voices;
                app.instrument_manager = selected == Category::Instruments;
                ui.ctx().request_repaint();
            }
        },
    );
}
