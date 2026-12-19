use super::State;
use crate::app::App;
use crate::ui::resource_manager::{self, Category};
use eframe::egui::*;

pub(super) fn show(app: &mut App, ui: &mut Ui, state: &mut State) {
    resource_manager::toolbar_style(ui);
    let wide = ui.available_width() >= 670.0;
    if wide {
        ui.horizontal(|ui| {
            resource_manager::search_products(
                app, ui, &mut state.query, 350.0, Category::Voices,
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                actions(app, ui, state)
            });
        });
    } else {
        resource_manager::search_products(
            app, ui, &mut state.query, ui.available_width(), Category::Voices,
        );
        ui.add_space(10.0);
        ui.horizontal_wrapped(|ui| actions(app, ui, state));
    }
}

fn actions(app: &mut App, ui: &mut Ui, state: &mut State) {
    let reverse = ui.layout().main_dir() == Direction::RightToLeft;
    if reverse {
        super::filters::show(app, ui, state);
        sorting(ui, state, true);
        refresh(app, ui);
    } else {
        refresh(app, ui);
        sorting(ui, state, false);
        super::filters::show(app, ui, state);
    }
}

fn sorting(ui: &mut Ui, state: &mut State, _reverse: bool) { crate::ui::resource_manager::sorting(ui,&mut state.sort); }

fn refresh(app: &mut App, ui: &mut Ui) {
    if ui
        .add_enabled(
            !app.synthesis.library.is_scanning() && app.synthesis.library.settings.has_databases(),
            Button::new(crate::i18n::t("Refresh")).min_size(vec2(52.0, 36.0)),
        )
        .clicked()
    {
        app.synthesis.rescan_voices();
    }
}
