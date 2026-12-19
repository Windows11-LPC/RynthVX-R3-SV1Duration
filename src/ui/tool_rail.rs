use super::{
    child,
    control_hints::{Hint, hint, hint_with_shortcut},
    icons::{Icon, IconButton},
    state::Column,
    theme::*,
};
use crate::app::App;
use eframe::egui::*;
mod docking;
pub use docking::{GAP, Slot, cards_area, edge_rect, resolve, show as dock};

pub const WIDTH: f32 = 42.0;

fn show(app: &mut App, ui: &mut Ui) -> Response {
    let rect = ui.max_rect();

    ui.painter().rect_filled(rect, 4, PANEL());
    ui.painter()
        .rect_stroke(rect, 4, Stroke::new(1.0, BORDER()), StrokeKind::Inside);

    let grip = Rect::from_min_size(rect.min + vec2(3.0, 3.0), vec2(rect.width() - 6.0, 10.0));
    let mut drag = ui.interact(grip, Id::new("tool-rail-grip"), Sense::drag());
    if drag.hovered() || drag.dragged() {
        for x in [-5.0, 0.0, 5.0] {
            ui.painter()
                .circle_filled(grip.center() + vec2(x, 0.0), 1.0, MUTED());
        }
    }
    let content_rect = Rect::from_min_max(
        pos2(rect.left() + 3.0, grip.bottom() + 5.0),
        rect.max - vec2(3.0, 5.0),
    );
    let mut content = child(ui, content_rect, "rail-content");
    content.spacing_mut().item_spacing.y = 12.0;
    let instrument = app.editor.current_track().is_instrument();
    let panels: &[_] = if instrument {
        &[
            Column::Voice,
            Column::Note,
            Column::Dictionary,
            Column::Effects,
            Column::Render,
            Column::Script,
        ]
    } else {
        &Column::PANELS
    };
    for &panel in panels {
        if content
            .add(
                button(
                    if instrument {
                        super::instruments::icon(panel)
                    } else {
                        panel.icon()
                    },
                    if instrument {
                        super::instruments::label(panel)
                    } else {
                        panel.label()
                    },
                )
                .control_hint(panel_hint(panel, instrument))
                .selected(if instrument && panel == Column::Dictionary {
                    app.instrument_mixer && !app.settings
                } else {
                    app.view.columns.contains(&panel) && !app.view.auto_hidden.contains(&panel)
                }),
            )
            .clicked()
        {
            if instrument && panel == Column::Dictionary {
                app.instrument_mixer = !app.instrument_mixer;
            } else {
                app.view.toggle(panel);
            }
        }
    }

    if !instrument {
        let mut lab =
            button(Icon::Retake, crate::i18n::t("VOICE_LAB")).selected(app.voice_finetuning.open);
        if app.voice_finetuning.open {
            lab = lab.background(crate::ui::theme::accent(ui).gamma_multiply(0.58));
        }
        if content
            .add_enabled(app.rocoflex.provider.is_some(), lab)
            .on_disabled_hover_text(crate::i18n::t("ROCOFLEX_UNAVAILABLE"))
            .clicked()
        {
            app.voice_finetuning.open = !app.voice_finetuning.open;
        }
    }
    content.add_space(7.0);
    let (separator, _) = content.allocate_exact_size(vec2(WIDTH - 6.0, 1.0), Sense::hover());
    content.painter().hline(
        separator.x_range(),
        separator.center().y,
        Stroke::new(1.0, EDGE()),
    );
    content.add_space(5.0);
    if content
        .add(button(Icon::Product, crate::i18n::t("Product Manager")).control_hint(hint(
            "Product Manager",
            "Install and uninstall voices.",
        )))
        .clicked()
    {
        if instrument {
            app.instrument_manager = true;
        } else {
            app.voice_manager = true;
        }
    }
    if content
        .add(button(Icon::Settings, crate::i18n::t("Settings")).control_hint(hint(
            "Settings",
            "Adjust the audio settings, customize the interface, and configure the keyboard shortcuts.",
        )))
        .clicked()
    {
        app.settings = true;
    }
    let blank = Rect::from_min_max(
        pos2(rect.left() + 3.0, content.min_rect().bottom() + 4.0),
        rect.max - vec2(3.0, 3.0),
    );
    if blank.is_positive() {
        drag = drag.union(ui.interact(blank, Id::new("tool-rail-blank"), Sense::drag()));
    }
    drag.on_hover_cursor(CursorIcon::Grab)
}

fn button(icon: Icon, label: &'static str) -> IconButton {
    IconButton::new(icon, label)
        .size(Vec2::splat(WIDTH - 6.0))
        .icon_size(20.0)
}

fn panel_hint(panel: Column, instrument: bool) -> Hint {
    match (instrument, panel) {
        (true, Column::Note) => hint_with_shortcut(
            "Notes Panel",
            "Ctrl+B",
            "Customize the selected notes, articulations, retakes, and other detailed edits.",
        ),
        (true, Column::Voice) => hint(
            "Instrument Panel",
            "Set an instrument for the current track, or customize ensemble, performance, and tuning settings.",
        ),
        (true, Column::Dictionary) => hint(
            "Mixer Panel",
            "Open the microphone mixer and room simulation for the current instrument.",
        ),
        (false, Column::Note) => hint_with_shortcut(
            "Notes Panel",
            "Ctrl+B",
            "Customize the selected notes, perform retakes, and other detailed edits.",
        ),
        (false, Column::Voice) => hint(
            "Voice Panel",
            "Set a voice for the current group, or customize the Vocal Modes and other parameters for the whole group.",
        ),
        (false, Column::Dictionary) => hint(
            "Dictionary Panel",
            "Override the pronunciation of lyrics for a certain language, and apply the dictionary to the current group.",
        ),
        (_, Column::Effects) => hint(
            "Effects Panel",
            "Add a project-wide spatial simulation and configure audio effects on the current track.",
        ),
        (_, Column::Render) => hint(
            "Render Panel",
            "Export the whole project as an audio file, or select the tracks and export them as stems.",
        ),
        (_, Column::Script) => hint(
            "Scripts Panel",
            "Add your own or community scripts to the script folder to extend RynthVX.",
        ),
        (_, Column::Editor) => hint("Editor", ""),
    }
}
