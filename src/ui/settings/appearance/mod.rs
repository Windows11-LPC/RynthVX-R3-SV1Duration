//! Settings ▸ Appearance: theme presets, color editing and `.rvtheme` files.

mod group;
mod presets;
mod preview;
mod snapshot;
mod swatches;

use crate::{
    app::App,
    ui::theme::{
        Palette, TEXT,
        library::{self, Custom, ThemeFile},
    },
};
use eframe::egui::*;

/// Session state of the Appearance page; the active palette itself lives in preferences.
#[derive(Default)]
pub struct Appearance {
    custom: Vec<Entry>,
    /// Textures of the built-in presets' screenshots, in [`library::builtins`] order.
    previews: Vec<Preview>,
    scanned: bool,
    name: String,
    message: Option<Message>,
}

struct Entry {
    custom: Custom,
    texture: Option<TextureHandle>,
    texture_failed: bool,
}

#[derive(Default)]
struct Preview {
    texture: Option<TextureHandle>,
    texture_failed: bool,
}

enum Message {
    Info(String),
    Error(String),
}

impl Appearance {
    fn rescan(&mut self) {
        let (custom, errors) = library::scan();
        self.custom = custom
            .into_iter()
            .map(|custom| Entry { custom, texture: None, texture_failed: false })
            .collect();
        self.previews.resize_with(library::builtins().len(), Default::default);
        self.scanned = true;
        if !errors.is_empty() {
            self.message = Some(Message::Error(errors.join("\n")));
        }
    }

    fn find_custom(&self, name: &str) -> Option<&Entry> {
        let name = name.trim();
        self.custom.iter().find(|entry| entry.custom.theme.name.eq_ignore_ascii_case(name))
    }

    /// Palette of the preset the current colors were picked from, if it still exists.
    fn preset_palette(&self, name: &str) -> Option<Palette> {
        library::builtin(name)
            .map(|builtin| builtin.palette)
            .or_else(|| self.find_custom(name).map(|entry| entry.custom.theme.palette))
    }
}

pub fn show(app: &mut App, ui: &mut Ui) {
    scan(app);
    group::show(ui, crate::i18n::t("Presets"), |ui| presets::show(app, ui));
    ui.add_space(14.0);
    group::show(ui, crate::i18n::t("Colors"), |ui| swatches::show(app, ui));
    ui.add_space(14.0);
    save_row(app, ui);
}

/// The theme preset box on its own, as first-run setup shows it.
pub fn preset_grid(app: &mut App, ui: &mut Ui) {
    scan(app);
    group::show(ui, crate::i18n::t("Presets"), |ui| presets::show(app, ui));
}

fn scan(app: &mut App) {
    if !app.appearance.scanned {
        app.appearance.rescan();
        if app.appearance.name.is_empty() && library::builtin(&app.preferences.theme_preset).is_none() {
            app.appearance.name.clone_from(&app.preferences.theme_preset);
        }
    }
}

fn apply_preset(app: &mut App, name: &str, palette: Palette, custom: bool) {
    app.preferences.theme = palette;
    app.preferences.theme_preset = name.to_owned();
    app.appearance.name = if custom { name.to_owned() } else { String::new() };
    app.appearance.message = None;
}

fn save_row(app: &mut App, ui: &mut Ui) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let name_width = (ui.available_width() - 250.0).clamp(120.0, 260.0);
        super::widgets::text_field(ui,
            TextEdit::singleline(&mut app.appearance.name)
                .hint_text(crate::i18n::t("Theme Name"))
                .desired_width(name_width)
                .char_limit(64),
        );
        let overwrite = app.appearance.find_custom(&app.appearance.name).is_some();
        let save = ui
            .add_enabled(!app.appearance.name.trim().is_empty(), Button::new(crate::i18n::t("Save Theme")))
            .on_hover_text(crate::i18n::t(if overwrite {
                "Overwrite this custom theme. A screenshot of the workspace becomes its thumbnail."
            } else {
                "Save the current colors as a custom theme. A screenshot of the workspace becomes its thumbnail."
            }));
        if save.clicked() {
            save_theme(app, ui.ctx());
        }
        if ui.button(crate::i18n::t("Import…")).clicked() {
            import(app);
        }
        let selected = app.appearance.find_custom(&app.preferences.theme_preset).map(|entry| entry.custom.path.clone());
        let export = ui
            .add_enabled(selected.is_some(), Button::new(crate::i18n::t("Export…")))
            .on_disabled_hover_text(crate::i18n::t("Select a saved custom theme to export it."));
        if export.clicked() && let Some(path) = selected {
            export_theme(app, &path);
        }
    });
    match &app.appearance.message {
        Some(Message::Info(text)) => {
            ui.label(RichText::new(text).size(11.0).color(TEXT()));
        }
        Some(Message::Error(text)) => {
            ui.label(RichText::new(text).size(11.0).color(Color32::from_rgb(218, 142, 126)));
        }
        None => {}
    }
}

fn save_theme(app: &mut App, ctx: &Context) {
    let name = match library::validate_name(&app.appearance.name) {
        Ok(name) => name.to_owned(),
        Err(error) => return app.appearance.message = Some(Message::Error(error)),
    };
    if library::builtin(&name).is_some() {
        app.appearance.message = Some(Message::Error(
            crate::i18n::t("Built-in themes can't be overwritten. Choose another name.").into(),
        ));
        return;
    }
    let thumbnail = snapshot::thumbnail(app, ctx);
    let failure = thumbnail.as_ref().err().cloned();
    store(app, ThemeFile { name, palette: app.preferences.theme, thumbnail: thumbnail.ok() });
    if let (Some(error), Some(Message::Info(text))) = (failure, &mut app.appearance.message) {
        text.push_str(&format!(" ({error})"));
    }
}

/// Writes a theme with its thumbnail and selects it.
fn store(app: &mut App, theme: ThemeFile) {
    let path = match app.appearance.find_custom(&theme.name) {
        Some(entry) => Ok(entry.custom.path.clone()),
        None => library::directory().map(|directory| unique_path(&directory, &theme.name)),
    };
    let result = path.and_then(|path| theme.write(&path));
    app.appearance.rescan();
    match result {
        Ok(()) => {
            app.preferences.theme_preset.clone_from(&theme.name);
            app.appearance.message = Some(Message::Info(if theme.thumbnail.is_some() {
                crate::lformat!("Saved theme “{}”.", theme.name)
            } else {
                crate::lformat!("Saved theme “{}” without a thumbnail.", theme.name)
            }));
        }
        Err(error) => app.appearance.message = Some(Message::Error(error)),
    }
}

fn unique_path(directory: &std::path::Path, name: &str) -> std::path::PathBuf {
    let first = directory.join(library::file_name(name));
    if !first.exists() {
        return first;
    }
    (2..)
        .map(|index| directory.join(library::file_name(&format!("{name} ({index})"))))
        .find(|path| !path.exists())
        .expect("an unused theme file name")
}

fn unique_name(appearance: &Appearance, name: &str) -> String {
    let taken = |candidate: &str| library::builtin(candidate).is_some() || appearance.find_custom(candidate).is_some();
    if !taken(name) {
        return name.to_owned();
    }
    (2..)
        .map(|index| format!("{name} ({index})"))
        .find(|candidate| !taken(candidate))
        .expect("an unused theme name")
}

fn import(app: &mut App) {
    let Some(source) = rfd::FileDialog::new()
        .set_title(crate::i18n::t("Import Theme"))
        .add_filter("RynthVX Theme", &[library::EXTENSION])
        .pick_file()
    else {
        return;
    };
    let result = ThemeFile::read(&source).and_then(|mut theme| {
        theme.name = unique_name(&app.appearance, &theme.name);
        let directory = library::directory()?;
        theme.write(&unique_path(&directory, &theme.name))?;
        Ok(theme)
    });
    app.appearance.rescan();
    match result {
        Ok(theme) => {
            apply_preset(app, &theme.name, theme.palette, true);
            app.appearance.message = Some(Message::Info(crate::lformat!("Imported theme “{}”.", theme.name)));
        }
        Err(error) => app.appearance.message = Some(Message::Error(error)),
    }
}

fn export_theme(app: &mut App, path: &std::path::Path) {
    let Some(target) = rfd::FileDialog::new()
        .set_title(crate::i18n::t("Export Theme"))
        .add_filter("RynthVX Theme", &[library::EXTENSION])
        .set_file_name(path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default())
        .save_file()
    else {
        return;
    };
    let target = if target.extension().is_some_and(|e| e == library::EXTENSION) {
        target
    } else {
        target.with_extension(library::EXTENSION)
    };
    app.appearance.message = Some(
        match ThemeFile::read(path).and_then(|theme| theme.write(&target)) {
            Ok(()) => Message::Info(crate::lformat!("Exported to {}.", target.display())),
            Err(error) => Message::Error(error),
        },
    );
}

fn delete(app: &mut App, path: &std::path::Path) {
    let result = std::fs::remove_file(path).map_err(|e| format!("{}: {e}", path.display()));
    app.appearance.rescan();
    if let Err(error) = result {
        app.appearance.message = Some(Message::Error(error));
    }
}



