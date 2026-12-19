use crate::{
    app::App,
    model::Parameter,
    ui::{
        control_hints::{Hint, ResponseHintExt, hint},
        icons::{Icon, IconButton},
        state::{CurveTool, DragPayload, Lane},
        theme::*,
        timeline::GUTTER,
    },
};
use eframe::egui::*;

mod tool_icons;

/// Height of the parameter lane toolbar.
pub(super) const HEIGHT: f32 = 32.0;
const BUTTON: Vec2 = vec2(32.0, 24.0);
const BUTTON_GAP: f32 = 2.0;

struct VocalModeComponent {
    short: &'static str,
    full: &'static str,
    param: Parameter,
}

struct VocalModeOption {
    name: String,
    components: Vec<VocalModeComponent>,
}

struct ExperimentalCategory {
    label: &'static str,
    entries: Vec<Parameter>,
}

impl ExperimentalCategory {
    fn contains(&self, active: &Parameter) -> bool {
        self.entries.iter().any(|param| param == active)
    }
}

pub(super) fn show(app: &mut App, ui: &mut Ui, lane: &mut Lane) {
    let settings = app.synthesis.library.settings.experiments;
    let component_curves = settings.active(settings.component_curves);
    let is_sv2 = !app
        .voice_inventory()
        .and_then(|v| v.configuration.as_ref())
        .is_some_and(|c| c.family != crate::synthesis::voice::VoiceFamily::Sv2);
    let modes: Vec<VocalModeOption> = app
        .voice_inventory()
        .and_then(|v| v.configuration.as_ref())
        .map(|v| v.vocal_mode_names().to_vec())
        .unwrap_or_default()
        .into_iter()
        .map(|name| {
            let components = if component_curves {
                [
                    ("pitch", "P", "Pitch"),
                    ("timbre", "T", "Timbre"),
                    ("pronunciation", "Pr", "Pronunciation"),
                ]
                .into_iter()
                .filter(|(key, _, _)| is_sv2 || *key == "timbre")
                .map(|(key, short, full)| VocalModeComponent {
                    short,
                    full,
                    param: Parameter::Experimental {
                        key: format!("vocalModeComponent_{key}:{name}"),
                        label: format!("{name} · {}", crate::i18n::t(full)),
                    },
                })
                .collect()
            } else {
                Vec::new()
            };
            VocalModeOption { name, components }
        })
        .collect();
    let controls = (settings.active(settings.dds_controls) || settings.active(settings.voice_blending))
        .then(|| app.editor.experiment_controls().ok())
        .flatten()
        .map(|(_, controls)| controls);
    let mut categories = Vec::new();
    if settings.active(settings.dds_controls)
        && let Some(controls) = controls.as_ref()
    {
        let mut entries = Vec::new();
        if controls.dds.default_as_style {
            entries.push(Parameter::Experimental {
                key: "ddsDefaultStyle".into(),
                label: "Default vocal mode offset".into(),
            });
        }
        for (index, slot) in controls.dds.phonemes.iter().enumerate() {
            entries.push(Parameter::Experimental {
                key: format!("ddsPhoneMix_{}", slot.id),
                label: format!("{} · {}", index + 1, slot.token),
            });
        }
        if !entries.is_empty() {
            categories.push(ExperimentalCategory {
                label: "Additional Synthesis Controls",
                entries,
            });
        }
    }
    if settings.active(settings.growl) {
        categories.push(ExperimentalCategory {
            label: "Growl",
            entries: [
                ("growl_amplitude", "Growl Amplitude"),
                ("growl_frequency", "Growl Frequency"),
            ]
            .into_iter()
            .map(|(key, label)| Parameter::Experimental {
                key: key.into(),
                label: label.into(),
            })
            .collect(),
        });
    }
    if settings.active(settings.voice_blending)
        && let Some(controls) = controls.as_ref()
    {
        let entries: Vec<_> = controls
            .voices
            .iter()
            .map(|target| {
                let name = app.synthesis.library.entry(&target.voice).map_or_else(
                    || target.voice.revision.to_string(),
                    |e| format!("{} · {}", e.display_name, e.revision),
                );
                Parameter::Experimental {
                    key: format!("voiceBlend_{}:{}", target.voice.database_id, target.voice.revision),
                    label: format!("{} · {name}", crate::i18n::t("Voice blend offset")),
                }
            })
            .collect();
        if !entries.is_empty() {
            categories.push(ExperimentalCategory {
                label: "Voice Blending",
                entries,
            });
        }
    }
    ui.spacing_mut().item_spacing.x = 0.0;
    ui.visuals_mut().button_frame = false;
    ui.spacing_mut().button_padding.x = 0.0;
    ui.horizontal_centered(|ui| {
        let (r, response) = ui.allocate_exact_size(vec2(GUTTER, HEIGHT), Sense::drag());
        Icon::Curve.paint(ui, Rect::from_center_size(r.center(), Vec2::splat(tool_icons::ICON_SIZE)), MUTED());
        response.dnd_set_drag_payload(DragPayload::Lane(lane.id));
        ui.add_space(12.0);
        selector(
            app,
            ui,
            &mut lane.foreground,
            &modes,
            &categories,
            TEXT(),
            hint(
                "Parameter for Editing",
                "Set the parameter on the foreground to be edited.",
            ),
        );
        ui.add_space(8.0);
        if ui
            .add(
                IconButton::new(Icon::Swap, crate::i18n::t("Swap foreground and background parameters"))
                    .control_hint(hint("Exchange Button", "Swap edit/display parameters."))
                    .size(vec2(14.0, HEIGHT - 2.0))
                    .icon_size(14.0),
            )
            .clicked()
        {
            std::mem::swap(&mut lane.foreground, &mut lane.background);
        }
        ui.add_space(8.0);
        selector(
            app,
            ui,
            &mut lane.background,
            &modes,
            &categories,
            MUTED(),
            hint(
                "Parameter for Display",
                "Set the parameter on the background to be displayed.",
            ),
        );

        ui.add_enabled_ui(lane.foreground != Parameter::Rap && super::parameter_unavailable(app,&lane.foreground).is_none(), |ui| {
        separator(ui, 10.0, 6.0);
        for (index, (tool, tool_hint)) in [
            (
                CurveTool::Point,
                hint("Control Point Tool", "Edit the parameter by adding and moving control points."),
            ),
            (
                CurveTool::Pencil,
                hint(
                    "Freehand Drawing Tool",
                    "Edit the parameter by drawing curves, which will be converted into control points internally.",
                ),
            ),
            (
                CurveTool::Line,
                hint(
                    "Line Drawing Tool",
                    "Edit the parameter by drawing straight lines. This will erase all existing points overlapping with the line.",
                ),
            ),
        ].into_iter().enumerate() {
            if index > 0 {ui.add_space(BUTTON_GAP);}
            if tool_button(ui, lane.tool == tool, tool_hint, |ui, r, c| tool_icons::tool(ui, r, c, tool)).clicked()
            {
                lane.tool = tool;
            }
        }
        separator(ui, 2.0, 8.0);
        let mode = app
            .editor
            .group()
            .and_then(|g| g.automation(&lane.foreground))
            .map_or("cubic", |c| c.mode.as_str())
            .to_owned();
        for (index, (value, mode_hint)) in [
            ("linear", hint("Linear Interpolation Mode", "Connect the points with straight lines.")),
            ("cosine", hint("Cosine Interpolation Mode", "Connect the points with cosine curves.")),
            ("cubic", hint("Spline Interpolation Mode", "Connect the points with cubic splines.")),
        ].into_iter().enumerate() {
            if index > 0 {ui.add_space(BUTTON_GAP);}
            if ui
                .add_enabled_ui(app.editor.reference.is_some(), |ui| {
                    tool_button(ui, mode == value, mode_hint, |ui, r, c| tool_icons::interpolation(ui, r, c, value))
                })
                .inner
                .clicked()
            {
                app.editor.begin(crate::i18n::t("Parameter Interpolation"));
                app.editor
                    .group_mut()
                    .unwrap()
                    .automation_mut(&lane.foreground)
                    .mode = value.into();
                app.editor.finish();
            }
        }
        // The button groups are 98 wide with a 2px overhang on the last button.
        ui.add_space(10.0);
        ui.add_space(1.0);
        ui.label(RichText::new(crate::i18n::t("Zoom")).color(MUTED()));
        ui.add_space(1.0 + 4.0);
        ui.add_sized(
            vec2(44.0, BUTTON.y),
            DragValue::new(&mut lane.zoom)
                .range(50.0..=200.0)
                .speed(10.0)
                .suffix("%"),
        );
        });
    });
}

const CHECK_GUTTER: f32 = 12.0;
const PILL_SEG_W: f32 = 22.0;

fn is_parameter_edited(app: &App, parameter: &Parameter) -> bool {
    app.editor
        .group()
        .and_then(|g| g.automation(parameter))
        .is_some_and(|a| !a.points.is_empty())
}

fn draw_checkmark(ui: &Ui, rect: Rect, color: Color32) {
    let c = rect.center();
    ui.painter().line_segment(
        [pos2(c.x - 3.2, c.y + 0.3), pos2(c.x - 0.8, c.y + 2.8)],
        Stroke::new(1.5, color),
    );
    ui.painter().line_segment(
        [pos2(c.x - 0.8, c.y + 2.8), pos2(c.x + 3.8, c.y - 2.4)],
        Stroke::new(1.5, color),
    );
}

fn menu_width(ui: &Ui, font: &FontId, labels: impl Iterator<Item = String>) -> f32 {
    let text_width = labels
        .map(|label| {
            ui.painter()
                .layout_no_wrap(label, font.clone(), TEXT())
                .size()
                .x
        })
        .fold(0.0_f32, f32::max);
    (text_width + CHECK_GUTTER + 2.0 * ui.spacing().button_padding.x + 22.0).max(10.0 * font.size)
}

fn selector(
    app: &App,
    ui: &mut Ui,
    parameter: &mut Parameter,
    modes: &[VocalModeOption],
    categories: &[ExperimentalCategory],
    color: Color32,
    hint_info: Hint,
) {
    let reason = super::parameter_unavailable(app, parameter);
    let response = ui
        .menu_button(
            RichText::new(crate::ui::parameter_label(parameter)).color(if reason.is_some() {
                MUTED()
            } else {
                color
            }),
            |ui| {
                ui.visuals_mut().button_frame = true;
                let active_accent = accent(ui);
                ui.visuals_mut().selection.bg_fill = active_accent.lerp_to_gamma(PANEL(), 0.32);
                ui.visuals_mut().selection.stroke = Stroke::new(1.0, active_accent);
                let font = TextStyle::Button.resolve(ui.style());
                let max_components = modes.iter().map(|m| m.components.len()).max().unwrap_or(0);
                let pill_reserve = if max_components > 0 {
                    4.0 + max_components as f32 * PILL_SEG_W
                } else {
                    0.0
                };
                let width = menu_width(
                    ui,
                    &font,
                    Parameter::ALL
                        .iter()
                        .map(|p| crate::ui::parameter_label(p).into_owned())
                        .chain(
                            categories
                                .iter()
                                .map(|c| crate::i18n::t(c.label).to_owned()),
                        )
                        .chain(
                            [
                                crate::i18n::t("Base Parameters"),
                                crate::i18n::t("Vocal Mode"),
                                crate::i18n::t("Experimental controls"),
                            ]
                            .map(str::to_owned),
                        ),
                )
                .max(menu_width(ui, &font, modes.iter().map(|m| m.name.clone())) + pill_reserve);
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(width);
                        ui.label(RichText::new(crate::i18n::t("Base Parameters")).color(MUTED()));
                        for p in Parameter::ALL {
                            let label = crate::ui::parameter_label(&p).into_owned();
                            let reason = super::parameter_unavailable(app, &p);
                            let edited = is_parameter_edited(app, &p);
                            parameter_option(ui, parameter, p, &label, width, reason, edited);
                        }
                    });
                    ui.vertical(|ui| {
                        ui.set_width(width);
                        ui.label(RichText::new(crate::i18n::t("Vocal Mode")).color(MUTED()));
                        for mode in modes {
                            vocal_mode_option(app, ui, &font, parameter, mode, width);
                        }
                        if !categories.is_empty() {
                            ui.separator();
                            ui.label(
                                RichText::new(crate::i18n::t("Experimental controls"))
                                    .color(MUTED()),
                            );
                            for category in categories {
                                let cat_width = menu_width(
                                    ui,
                                    &font,
                                    category
                                        .entries
                                        .iter()
                                        .map(|value| crate::ui::parameter_label(value).into_owned()),
                                );
                                experimental_submenu(
                                    ui,
                                    crate::i18n::t(category.label),
                                    category.contains(parameter),
                                    width,
                                    cat_width,
                                    |ui| {
                                        for value in &category.entries {
                                            parameter_option(
                                                ui,
                                                parameter,
                                                value.clone(),
                                                &crate::ui::parameter_label(value),
                                                cat_width,
                                                super::parameter_unavailable(app, value),
                                                is_parameter_edited(app, value),
                                            );
                                        }
                                    },
                                );
                            }
                        }
                    });
                });
            },
        )
        .response;
    if let Some(reason) = reason {
        response.on_hover_text(crate::i18n::t(reason));
    } else {
        response.control_hint(ui, hint_info);
    }
}

fn vocal_mode_option(
    app: &App,
    ui: &mut Ui,
    font: &FontId,
    parameter: &mut Parameter,
    mode: &VocalModeOption,
    width: f32,
) {
    let value = Parameter::VocalMode(format!("vocalMode_{}", mode.name));
    let edited = is_parameter_edited(app, &value);
    if mode.components.is_empty() {
        parameter_option(ui, parameter, value, &mode.name, width, None, edited);
        return;
    }

    let row_h = ui.spacing().interact_size.y;
    let count = mode.components.len();
    let pill_w = count as f32 * PILL_SEG_W;
    let gap = 4.0;
    let main_w = (width - pill_w - gap).max(20.0);
    let selected = *parameter == value;

    ui.allocate_ui_with_layout(vec2(width, row_h), Layout::left_to_right(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let response = option_button(ui, vec2(main_w, row_h), selected, &mode.name, true, edited);
        if response.clicked() {
            *parameter = value;
            Popup::close_all(ui.ctx());
            ui.close();
        }
        ui.add_space(gap);

        let (pill_rect, _) = ui.allocate_exact_size(vec2(pill_w, row_h), Sense::hover());
        ui.painter().rect_filled(pill_rect, CONTROL_RADIUS, crate::ui::theme::BUTTON());
        let seg_w = pill_w / count as f32;
        for (i, component) in mode.components.iter().enumerate() {
            let seg_rect = Rect::from_min_size(
                pos2(pill_rect.left() + i as f32 * seg_w, pill_rect.top()),
                vec2(seg_w, row_h),
            );
            let unavailable = super::parameter_unavailable(app, &component.param);
            let active = *parameter == component.param;
            let comp_edited = is_parameter_edited(app, &component.param);
            let seg = ui
                .interact(
                    seg_rect,
                    ui.id().with(("vm-pill", &mode.name, i)),
                    if unavailable.is_none() {
                        Sense::click()
                    } else {
                        Sense::hover()
                    },
                )
                .on_hover_cursor(if unavailable.is_none() {
                    CursorIcon::PointingHand
                } else {
                    CursorIcon::Default
                });

            let hovered = seg.hovered() && unavailable.is_none();
            if active || seg.is_pointer_button_down_on() {
                ui.painter().rect_filled(
                    seg_rect,
                    CONTROL_RADIUS,
                    BUTTON_ACTIVE().lerp_to_gamma(TEXT(), 0.22),
                );
            } else if hovered {
                ui.painter().rect_filled(
                    seg_rect,
                    CONTROL_RADIUS,
                    BUTTON_HOVER().lerp_to_gamma(TEXT(), 0.12),
                );
            }

            let text_color = if unavailable.is_some() {
                MUTED().gamma_multiply(0.5)
            } else if active || hovered {
                Color32::WHITE
            } else if comp_edited {
                TEXT()
            } else {
                ICON_TOOL()
            };
            let chip_font = FontId::new((font.size - 1.5).max(9.5), font.family.clone());
            ui.painter().text(
                seg_rect.center(),
                Align2::CENTER_CENTER,
                component.short,
                chip_font,
                text_color,
            );
            if comp_edited && !active {
                ui.painter().circle_filled(
                    pos2(seg_rect.right() - 4.0, seg_rect.top() + 4.0),
                    1.5,
                    accent(ui),
                );
            }

            if let Some(reason) = unavailable {
                seg.on_disabled_hover_text(crate::i18n::t(reason));
            } else {
                let clicked = seg.clicked();
                seg.on_hover_text(format!(
                    "{} · {}",
                    mode.name,
                    crate::i18n::t(component.full)
                ));
                if clicked {
                    *parameter = component.param.clone();
                    Popup::close_all(ui.ctx());
                    ui.close();
                }
            }
        }
    });
}

fn option_button(
    ui: &mut Ui,
    size: Vec2,
    selected: bool,
    label: &str,
    enabled: bool,
    edited: bool,
) -> Response {
    let response = ui
        .add_enabled_ui(enabled, |ui| {
            ui.add_sized(
                size,
                Button::selectable(selected, "")
                    .min_size(size)
                    .wrap_mode(TextWrapMode::Extend),
            )
        })
        .inner;
    let rect = response.rect;
    let pad_x = ui.spacing().button_padding.x;
    if edited {
        let check_rect = Rect::from_min_size(
            pos2(rect.left() + pad_x * 0.5, rect.top()),
            vec2(CHECK_GUTTER, rect.height()),
        );
        let check_color = if selected {
            Color32::WHITE
        } else {
            accent(ui)
        };
        draw_checkmark(ui, check_rect, check_color);
    }
    let font = TextStyle::Button.resolve(ui.style());
    let text_color = if !enabled {
        MUTED().gamma_multiply(0.6)
    } else if selected || response.hovered() {
        Color32::WHITE
    } else {
        TEXT()
    };
    let text_x = rect.left() + pad_x * 0.5 + CHECK_GUTTER + 2.0;
    ui.painter().text(
        pos2(text_x, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        font,
        text_color,
    );
    response
}

fn experimental_submenu(
    ui: &mut Ui,
    label: &str,
    active: bool,
    width: f32,
    submenu_width: f32,
    content: impl FnOnce(&mut Ui),
) {
    ui.allocate_ui_with_layout(
        vec2(width, ui.spacing().interact_size.y),
        Layout::top_down_justified(Align::Min),
        |ui| {
            let text = if active {
                RichText::new(label).color(accent(ui))
            } else {
                RichText::new(label)
            };
            ui.menu_button(text, |ui| {
                ui.visuals_mut().button_frame = true;
                let active_accent = accent(ui);
                ui.visuals_mut().selection.bg_fill = active_accent.lerp_to_gamma(PANEL(), 0.32);
                ui.visuals_mut().selection.stroke = Stroke::new(1.0, active_accent);
                ui.set_width(submenu_width);
                content(ui);
            });
        },
    );
}

fn parameter_option(
    ui: &mut Ui,
    parameter: &mut Parameter,
    value: Parameter,
    label: &str,
    width: f32,
    reason: Option<&'static str>,
    edited: bool,
) {
    let size = vec2(width, ui.spacing().interact_size.y);
    let response = option_button(ui, size, *parameter == value, label, reason.is_none(), edited);
    if let Some(reason) = reason {
        response.on_disabled_hover_text(crate::i18n::t(reason));
    } else if response.clicked() {
        *parameter = value;
        Popup::close_all(ui.ctx());
        ui.close();
    }
}
/// A 1px divider `before` px into a gap, followed by `after` px, inset 6px top and bottom.
fn separator(ui: &mut Ui, before: f32, after: f32) {
    let (r, _) = ui.allocate_exact_size(vec2(before + after, HEIGHT), Sense::hover());
    let x = (r.left() + before).round() + 0.5;
    ui.painter().vline(x, r.shrink2(vec2(0.0, 6.0)).y_range(), Stroke::new(1.0, DIVIDER()));
}
fn tool_button(ui: &mut Ui, selected: bool, hint_info: Hint, paint: impl FnOnce(&Ui, Rect, Color32)) -> Response {
    let (r, response) = ui.allocate_exact_size(BUTTON, Sense::click());
    if selected || response.hovered() && ui.is_enabled() {
        ui.painter().rect_filled(r, 2, if selected { BUTTON_ACTIVE() } else { BUTTON_HOVER() });
    }
    let tint = if !ui.is_enabled() {
        MUTED().gamma_multiply(0.5)
    } else if selected {
        TEXT()
    } else {
        MUTED()
    };
    paint(ui, r, tint);
    response.control_hint(ui, hint_info)
}
