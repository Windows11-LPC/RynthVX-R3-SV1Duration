use crate::ui::{child, icons::Icon, theme::*};
use eframe::egui::{text::LayoutJob, *};
use std::path::Path;

pub(super) const WARNING: Color32 = Color32::from_rgb(240, 192, 132);

/// A settings section header with a disclosure chevron, the divider line, and right-aligned actions.
/// Returns whether the section is open.
pub(super) fn section(
    ui: &mut Ui,
    id: &str,
    title: &str,
    default_open: bool,
    actions: impl FnOnce(&mut Ui),
) -> bool {
    let key = Id::new(("resources-section", id));
    let mut open = ui.ctx().data(|data| data.get_temp::<bool>(key)).unwrap_or(default_open);
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        ui.set_min_height(30.0);
        let galley = ui.painter().layout_no_wrap(
            title.to_owned(),
            super::super::settings_font(13.0),
            TEXT(),
        );
        let (rect, response) = ui.allocate_exact_size(
            vec2(22.0 + galley.size().x, 26.0),
            Sense::click(),
        );
        let icon = Rect::from_center_size(pos2(rect.left() + 7.0, rect.center().y), Vec2::splat(12.0));
        let tint = if response.hovered() { TEXT() } else { MUTED() };
        if open { Icon::ChevronDown } else { Icon::ChevronRight }.paint(ui, icon, tint);
        ui.painter().galley(
            pos2(rect.left() + 22.0, rect.center().y - galley.size().y / 2.0),
            galley,
            TEXT(),
        );
        response.widget_info(|| WidgetInfo::selected(WidgetType::CollapsingHeader, true, open, title));
        if response.clicked() {
            open = !open;
            ui.ctx().data_mut(|data| data.insert_temp(key, open));
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            actions(ui);
            let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
            ui.painter().hline(line.x_range(), line.center().y, Stroke::new(1.0, DIVIDER()));
        });
    });
    ui.add_space(4.0);
    open
}

/// Frameless text button used for section actions.
pub(super) fn text_button(ui: &mut Ui, label: &str, enabled: bool) -> bool {
    ui.scope(|ui| {
        // egui subtracts border width from button padding. Switching between
        // an unframed idle state and a fractional hover border nudges the text.
        let widgets = &mut ui.visuals_mut().widgets;
        for state in [&mut widgets.inactive, &mut widgets.hovered, &mut widgets.active] {
            state.bg_stroke = Stroke::NONE;
            state.expansion = 0.0;
        }
        ui.add_enabled(
            enabled,
            Button::new(RichText::new(label).color(TEXT())).frame_when_inactive(false),
        ).clicked()
    }).inner
}

pub(super) enum RowAction {
    Show,
    Change,
    Remove,
}

pub(super) struct FolderRow<'a> {
    pub path: &'a Path,
    pub is_default: bool,
    pub chips: &'a [&'static str],
    pub warning: Option<&'static str>,
}

impl<'a> FolderRow<'a> {
    pub fn new(path: &'a Path) -> Self {
        Self { path, is_default: false, chips: &[], warning: None }
    }
}

/// One folder on one line: icon, dimmed parent with bright leaf, tags, and an actions menu.
pub(super) fn folder_row(ui: &mut Ui, row: FolderRow<'_>) -> Option<RowAction> {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::hover());
    if ui.rect_contains_pointer(rect) {
        ui.painter().rect_filled(rect, 4, BUTTON_HOVER());
    }
    let mut action = None;
    let mut inner = child(ui, rect.shrink2(vec2(8.0, 0.0)), ui.id().with(("folder-row", row.path)));
    inner.horizontal_centered(|ui| {
        let (icon, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
        Icon::Folder.paint(ui, icon, MUTED());
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            crate::ui::resource_manager::more(ui, crate::i18n::t("Folder Actions"), |ui| {
                if ui.button(crate::i18n::t("Show in Explorer")).clicked() {
                    action = Some(RowAction::Show);
                }
                if !row.is_default {
                    if ui.button(crate::i18n::t("Change…")).clicked() {
                        action = Some(RowAction::Change);
                    }
                    if ui.button(crate::i18n::t("Remove")).clicked() {
                        action = Some(RowAction::Remove);
                    }
                }
            });
            for label in row.chips.iter().rev() {
                chip(ui, crate::i18n::t(label));
            }
            if let Some(warning) = row.warning {
                ui.label(RichText::new(crate::i18n::t(warning)).size(12.0).color(WARNING));
            }
            if row.is_default {
                tag(ui, crate::i18n::t("Default"));
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.add(Label::new(path_text(ui, row.path)).truncate().selectable(false))
                    .on_hover_text(row.path.display().to_string());
            });
        });
    });
    action
}

fn path_text(ui: &Ui, path: &Path) -> LayoutJob {
    let full = path.display().to_string();
    let leaf = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| full.clone());
    let parent = full.strip_suffix(leaf.as_str()).unwrap_or_default();
    let font_id = TextStyle::Body.resolve(ui.style());
    let mut job = LayoutJob::default();
    job.append(parent, 0.0, TextFormat { font_id: font_id.clone(), color: MUTED(), ..Default::default() });
    job.append(&leaf, 0.0, TextFormat { font_id, color: TEXT(), ..Default::default() });
    job
}

fn chip(ui: &mut Ui, label: &str) {
    let accent = accent(ui);
    let galley = ui.painter().layout_no_wrap(label.to_owned(), FontId::proportional(11.5), accent);
    let (rect, _) = ui.allocate_exact_size(galley.size() + vec2(14.0, 4.0), Sense::hover());
    ui.painter().rect_filled(rect, 4, accent.gamma_multiply(0.18));
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, accent);
}

fn tag(ui: &mut Ui, label: &str) {
    let galley = ui.painter().layout_no_wrap(label.to_owned(), FontId::proportional(11.0), MUTED());
    let (rect, _) = ui.allocate_exact_size(galley.size() + vec2(12.0, 2.0), Sense::hover());
    ui.painter().rect_stroke(rect, 4, Stroke::new(1.0, BORDER()), StrokeKind::Inside);
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, MUTED());
}

pub(super) enum OverrideAction {
    Pick,
    Clear,
}

/// A file or folder override shown as its name (or "Auto"), with Override/clear controls.
/// Lay out right to left.
pub(super) fn override_control(ui: &mut Ui, current: Option<&Path>) -> Option<OverrideAction> {
    let mut action = None;
    if current.is_some()
        && ui
            .add(crate::ui::icons::IconButton::new(Icon::Close, crate::i18n::t("Clear Override")))
            .clicked()
    {
        action = Some(OverrideAction::Clear);
    }
    let label = if current.is_some() { "Change…" } else { "Override…" };
    if ui.button(crate::i18n::t(label)).clicked() {
        action = Some(OverrideAction::Pick);
    }
    match current {
        Some(path) => {
            ui.add(
                Label::new(path.file_name().unwrap_or(path.as_os_str()).to_string_lossy())
                    .truncate(),
            )
            .on_hover_text(path.display().to_string());
        }
        None => {
            ui.label(RichText::new(crate::i18n::t("Auto")).color(MUTED()));
        }
    }
    action
}

/// A model key entered as text; empty means no override. Commits on Enter or focus loss.
/// Returns the new override when the user commits a changed, valid value.
pub(super) fn key_field(ui: &mut Ui, id: &str, current: Option<u64>) -> Option<Option<u64>> {
    let key = ui.make_persistent_id(("key-draft", id));
    let mut draft = ui
        .ctx()
        .data(|data| data.get_temp::<String>(key))
        .unwrap_or_else(|| current.map(|value| value.to_string()).unwrap_or_default());
    let response = super::super::widgets::text_field(
        ui,
        TextEdit::singleline(&mut draft)
            .hint_text(crate::i18n::t("Default"))
            .desired_width(ui.available_width()),
    );
    let parsed = if draft.trim().is_empty() {
        Ok(None)
    } else {
        crate::synthesis::voice::session_identity::parse_identity(&draft)
            .map(Some)
            .map_err(|error| error.to_string())
    };
    if let Err(error) = &parsed {
        ui.painter().rect_stroke(
            response.rect,
            4,
            Stroke::new(1.0, Color32::from_rgb(218, 142, 126)),
            StrokeKind::Inside,
        );
        response.clone().on_hover_text(error);
    }
    let mut result = None;
    if response.lost_focus()
        && let Ok(value) = parsed
    {
        ui.ctx().data_mut(|data| data.remove::<String>(key));
        if value != current {
            result = Some(value);
        }
        return result;
    }
    if response.has_focus() || parsed.is_err() {
        ui.ctx().data_mut(|data| data.insert_temp(key, draft));
    } else {
        ui.ctx().data_mut(|data| data.remove::<String>(key));
    }
    result
}
