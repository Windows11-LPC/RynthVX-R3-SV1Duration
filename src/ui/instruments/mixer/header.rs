use crate::{
    app::App,
    ui::icons::{Icon, IconButton},
};
use eframe::egui::*;

pub(super) struct Actions {
    pub close: bool,
    pub applied: bool,
    pub navigate: Option<u64>,
}

pub(super) fn show(app: &mut App, ui: &mut Ui, rect: Rect, color: Color32, fit: f32) -> Actions {
    let mut actions = Actions {
        close: false,
        applied: false,
        navigate: None,
    };
    let tracks: Vec<_> = app
        .editor
        .project
        .tracks
        .iter()
        .filter(|track| track.is_instrument())
        .map(|track| track.id)
        .collect();
    let index = tracks
        .iter()
        .position(|id| *id == app.editor.track)
        .unwrap_or(0);
    // Centered 244 x 32 preset row; close button occupies a 48 px right lane.
    let presets = Rect::from_center_size(rect.center(), vec2(244.0, 32.0) * fit);
    for (x, enabled, direction, icon, label) in [
        (14.0, index > 0, -1, Icon::ChevronLeft, "Previous Track"),
        (
            36.0,
            index + 1 < tracks.len(),
            1,
            Icon::ChevronRight,
            "Next Track",
        ),
    ] {
        let button = Rect::from_center_size(
            pos2(rect.left() + (x + 10.0) * fit, rect.center().y),
            vec2(20.0, 20.0) * fit,
        );
        let mut child = crate::ui::child(ui, button, ("microphone-track-nav", direction));
        if child
            .add_enabled(
                enabled,
                IconButton::new(icon, crate::i18n::t(label))
                    .size(button.size())
                    .icon_size(18.0 * fit),
            )
            .clicked()
        {
            actions.navigate = tracks.get((index as isize + direction) as usize).copied();
        }
    }
    let name_rect = Rect::from_min_max(
        pos2(rect.left() + 66.0 * fit, rect.top()),
        pos2(presets.left() - 12.0 * fit, rect.bottom()),
    );
    let mut name = crate::ui::child(ui, name_rect, "microphone-track-name");
    name.with_layout(Layout::left_to_right(Align::Center), |ui| {
        ui.add(Label::new(RichText::new(&app.editor.current_track().name).color(color)).truncate());
    });
    let mut controls = crate::ui::child(ui, presets, "microphone-presets");
    controls.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 3.0 * fit;
        for (direction, icon, label) in [
            (-1, Icon::ChevronLeft, "Previous Preset"),
            (1, Icon::ChevronRight, "Next Preset"),
        ] {
            if ui
                .add(
                    IconButton::new(icon, crate::i18n::t(label))
                        .framed()
                        .size(vec2(32.0, 32.0) * fit)
                        .icon_size(18.0 * fit),
                )
                .clicked()
            {
                actions.applied |= crate::ui::presets::cycle(
                    app,
                    crate::ui::presets::Kind::Microphones,
                    direction,
                );
            }
        }
        ui.allocate_ui_with_layout(
            vec2(174.0, 32.0) * fit,
            Layout::top_down(Align::Min),
            |ui| {
                ui.set_width(174.0 * fit);
                actions.applied |= crate::ui::presets::show_sized(
                    app,
                    ui,
                    crate::ui::presets::Kind::Microphones,
                    32.0 * fit,
                );
            },
        );
    });
    let close_rect = Rect::from_center_size(
        pos2(rect.right() - 24.0 * fit, rect.center().y),
        vec2(24.0, 24.0) * fit,
    );
    let mut close = crate::ui::child(ui, close_rect, "microphone-close");
    actions.close = close
        .add(
            IconButton::new(Icon::Close, crate::i18n::t("Close"))
                .size(close_rect.size())
                .icon_size(18.0 * fit),
        )
        .clicked();
    actions
}
