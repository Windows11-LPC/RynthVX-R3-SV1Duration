mod editor;
pub use editor::{
    EditorPreferences, EraseBehavior, GroupPaste, ImportCleanupHandling, PastePosition,
};
pub mod appearance;
mod audio;
mod checkbox;
mod pages;
mod executables;
mod experiments;
mod diagnostics;
mod override_controls;
mod vocoder;
mod waveform;
mod preferences;
mod graphics;
mod recording;
mod resources;
mod shortcuts;
mod heading;
mod widgets;
mod help;

use crate::{
    app::App,
    ui::{
        child,
        icons::{Icon, IconButton},
        theme::*,
    },
};
use eframe::egui::*;
pub use appearance::Appearance;
pub use preferences::Preferences;
pub use graphics::{GraphicsBackend, GraphicsInfo};
pub(crate) use audio::device_rows;
pub(crate) use pages::{default_track_row, language_row, scaling_row};

fn settings_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("Settings".into()))
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
enum Page {
    #[default]
    General,
    Appearance,
    Audio,
    Editing,
    Recording,
    Rendering,
    Shortcuts,
    Experiments,
    Diagnostics,
    Resources,
}

impl Page {
    const ALL: [Self; 10] = [
        Self::General,
        Self::Appearance,
        Self::Audio,
        Self::Editing,
        Self::Recording,
        Self::Rendering,
        Self::Shortcuts,
        Self::Resources,
        Self::Experiments,
        Self::Diagnostics,
    ];
    fn label(self) -> &'static str {
        match self {
            Self::Resources => crate::i18n::t("Resources"),
            Self::General => crate::i18n::t("General"),
            Self::Appearance => crate::i18n::t("Theme"),
            Self::Audio => crate::i18n::t("Audio & MIDI"),
            Self::Editing => crate::i18n::t("Editor"),
            Self::Recording => crate::i18n::t("Recording"),
            Self::Rendering => crate::i18n::t("Rendering"),
            Self::Experiments => crate::i18n::t("Experimental"),
            Self::Diagnostics => crate::i18n::t("Diagnostics"),
            Self::Shortcuts => crate::i18n::t("Shortcuts"),
        }
    }
}

const PAGE_ID: &str = "settings-page";

/// Opens Settings on the Resources page.
pub fn open_resources(app: &mut App, ctx: &Context) {
    ctx.data_mut(|data| data.insert_temp(Id::new(PAGE_ID), Page::Resources));
    app.settings = true;
}

pub fn show(app: &mut App, ctx: &Context) {
    let id = Id::new(PAGE_ID);
    let mut page = ctx.data_mut(|data| data.get_temp::<Page>(id).unwrap_or_default());
    let size = (ctx.content_rect().size() - vec2(40.0, 48.0))
        .min(vec2(800.0, 610.0))
        .max(vec2(240.0, 240.0));
    let before = app.preferences.clone();
    let mut close = false;
    let modal = Modal::new(Id::new("settings"))
        .backdrop_color(Color32::from_black_alpha(115))
        .frame(
            Frame::new()
                .fill(SURFACE())
                .corner_radius(4)
                .stroke(Stroke::new(1.0, DIVIDER())),
        )
        .show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            let header = Rect::from_min_size(rect.min, vec2(rect.width(), 50.0));
            heading::dialog_title(ui, header, crate::i18n::t("Settings"));
            let close_rect = Rect::from_center_size(
                pos2(header.right()-28.0, header.center().y), Vec2::splat(24.0),
            );
            close = ui.put(close_rect,
                IconButton::new(Icon::Close, crate::i18n::t("Close Settings"))
                    .size(Vec2::splat(24.0)).icon_size(13.0),
            ).clicked();
            ui.painter().hline(
                header.x_range(),
                header.bottom(),
                Stroke::new(1.0, PANEL()),
            );
            let nav_width = if size.x >= 680.0 { 188.0 } else { 148.0 };
            let split = rect.left() + nav_width;
            let nav_rect = Rect::from_min_max(
                pos2(rect.left() + 12.0, header.bottom() + 16.0),
                pos2(split - 16.0, rect.bottom() - 12.0),
            );
            let mut nav = child(ui, nav_rect, "settings-navigation");
            ScrollArea::vertical()
                .id_salt("settings-navigation-scroll")
                .show(&mut nav, |ui| {
                    ui.spacing_mut().item_spacing.y = 12.0;
                    for candidate in Page::ALL {
                        if navigation(ui, candidate, page == candidate).clicked() {
                            page = candidate;
                        }
                    }
                });
            ui.painter().vline(
                split,
                header.bottom() + 8.0..=rect.bottom() - 8.0,
                Stroke::new(1.0, DIVIDER()),
            );
            let content_rect = Rect::from_min_max(
                pos2(split + 20.0, header.bottom() + 8.0),
                rect.max - vec2(16.0, 12.0),
            );
            let mut content = child(ui, content_rect, ("settings-content", page));
            content.style_mut().text_styles.insert(TextStyle::Body, settings_font(13.0));
            content.style_mut().text_styles.insert(TextStyle::Button, settings_font(13.0));
            content.spacing_mut().item_spacing.y = 8.0;
            content.spacing_mut().interact_size.y = 28.0;
            content.visuals_mut().widgets.inactive.bg_fill = BUTTON_HOVER();
            content.visuals_mut().widgets.inactive.weak_bg_fill = BUTTON_HOVER();
            crate::ui::theme::set_widget_corner_radius(&mut content, 4);
            ScrollArea::vertical()
                .id_salt(("settings-page-scroll", page))
                .show(&mut content, |ui| {
                    ui.set_width(ui.available_width());
                    if page != Page::Shortcuts {
                        let title = heading::show(ui, page.label());
                        if page == Page::Resources {
                            resources::title_actions(app, ui, title.controls);
                        }
                        ui.add_space(12.0);
                    }
                    match page {
                        Page::Resources => resources::show(app, ui),
                        Page::General => pages::general(app, ui),
                        Page::Appearance => appearance::show(app, ui),
                        Page::Audio => audio::show(app, ui),
                        Page::Editing => pages::editing(app, ui),
                        Page::Recording => recording::show(app, ui),
                        Page::Rendering => pages::rendering(app, ui),
                        Page::Experiments => experiments::show(app,ui),
                        Page::Diagnostics => diagnostics::show(app, ui),
                        Page::Shortcuts => shortcuts::show(app, ui),
                    }
                });
        });
    ctx.data_mut(|data| data.insert_temp(id, page));
    if app.preferences != before {
        app.preferences.apply(ctx);
        let limit_or_location_changed = app.preferences.render_cache_max_gb != before.render_cache_max_gb
            || app.preferences.render_cache_location != before.render_cache_location;
        if limit_or_location_changed
            || app.preferences.render_threads != before.render_threads
            || app.preferences.render_cache_level != before.render_cache_level
        {
            app.sync_rendering_preferences(limit_or_location_changed);
        }
    }
    if close || (modal.is_top_modal && !modal.any_popup_open && modal.should_close()) {
        app.settings = false;
    }
}

fn navigation(ui: &mut Ui, page: Page, selected: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
    if selected || response.hovered() {
        ui.painter()
            .rect_filled(rect, 4, if selected { BUTTON_ACTIVE() } else { BUTTON() });
    }
    let icon = Rect::from_center_size(rect.left_center() + vec2(19.0, 0.0), Vec2::splat(18.0));
    match page {
        Page::Resources => Icon::Resources.paint(ui, icon, MUTED()),
        Page::Experiments => Icon::Experiments.paint(ui, icon, MUTED()),
        Page::Diagnostics => Icon::Diagnostics.paint(ui, icon, MUTED()),
        Page::General => Icon::Settings.paint(ui, icon, MUTED()),
        Page::Appearance => Icon::Palette.paint(ui, icon, MUTED()),
        Page::Editing => Icon::Notes.paint(ui, icon, MUTED()),
        Page::Recording => {
            ui.painter()
                .circle_stroke(icon.center(), 7.0, Stroke::new(1.0, MUTED()));
        }
        Page::Rendering => Icon::Render.paint(ui, icon, MUTED()),
        Page::Audio => widgets::speaker(ui, icon),
        Page::Shortcuts => widgets::keyboard(ui, icon),
    }
    let painter = ui.painter();
    let label = painter.layout_no_wrap(page.label().to_owned(), settings_font(13.0), TEXT());
    let cap = painter.layout_no_wrap("H".to_owned(), settings_font(13.0), TEXT()).mesh_bounds;
    let origin = pos2(rect.left() + 37.0, (rect.center().y - cap.center().y).round());
    painter.galley(origin, label, TEXT());
    response.widget_info(|| {
        WidgetInfo::selected(WidgetType::SelectableLabel, true, selected, page.label())
    });
    response.on_hover_cursor(CursorIcon::PointingHand)
}
