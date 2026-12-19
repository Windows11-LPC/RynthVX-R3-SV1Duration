mod binding;
mod catalog;
pub(crate) use binding::Binding;
pub(crate) use catalog::{ALL, Shortcut};
use eframe::egui::{Context, Key, Modifiers};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Shortcuts(BTreeMap<String, Option<Binding>>);

impl Shortcuts {
    pub(crate) fn binding(&self, shortcut: &Shortcut) -> Option<Binding> {
        self.0
            .get(shortcut.id)
            .copied()
            .unwrap_or(shortcut.default)
    }
    pub(crate) fn set(&mut self, shortcut: &Shortcut, binding: Option<Binding>) {
        if binding == shortcut.default {
            self.0.remove(shortcut.id);
        } else {
            self.0.insert(shortcut.id.into(), binding);
        }
    }
    pub(crate) fn conflict(&self, id: &str, binding: Binding) -> Option<&Shortcut> {
        ALL.iter()
            .find(|shortcut| shortcut.id != id && self.binding(shortcut) == Some(binding))
    }
    fn resolve(&self, key: Key, modifiers: Modifiers) -> Option<Binding> {
        let default = Binding::capture(key, modifiers);
        ALL.iter()
            .find(|shortcut| shortcut.default == Some(default))
            .map_or(Some(default), |shortcut| self.binding(shortcut))
    }
    pub(crate) fn consume(&self, ctx: &Context, key: Key, modifiers: Modifiers) -> bool {
        self.resolve(key, modifiers).is_some_and(|binding| {
            ctx.input_mut(|input| input.consume_key(binding.modifiers(), binding.key))
        })
    }
    pub(crate) fn consume_id(&self, ctx: &Context, id: &str) -> bool {
        ALL.iter()
            .find(|shortcut| shortcut.id == id)
            .and_then(|shortcut| self.binding(shortcut))
            .is_some_and(|binding| {
                ctx.input_mut(|input| input.consume_key(binding.modifiers(), binding.key))
            })
    }
    pub(crate) fn id_label(&self, id: &str) -> String {
        ALL.iter()
            .find(|shortcut| shortcut.id == id)
            .and_then(|shortcut| self.binding(shortcut))
            .map_or_else(String::new, Binding::label)
    }
    pub(crate) fn matches(
        &self,
        default_key: Key,
        default_modifiers: Modifiers,
        key: Key,
        modifiers: Modifiers,
    ) -> bool {
        self.resolve(default_key, default_modifiers)
            .is_some_and(|binding| binding.matches(key, modifiers))
    }
}

/// Menu hints follow the same bindings used by the command handlers.
pub(crate) fn menu_label(ctx: &Context, text: &str) -> String {
    let normalized = text
        .replace('←', "ArrowLeft")
        .replace('→', "ArrowRight")
        .replace('↑', "ArrowUp")
        .replace('↓', "ArrowDown");
    let defaults = Shortcuts::default();
    let bindings = ctx
        .data(|data| data.get_temp::<Shortcuts>(eframe::egui::Id::new("shortcut-menu-bindings")))
        .unwrap_or(defaults);
    ALL.iter()
        .find(|shortcut| {
            shortcut
                .default
                .is_some_and(|binding| binding.label() == crate::ui::chrome::shortcut_text(&normalized))
        })
        .map(|shortcut| {
            bindings
                .binding(shortcut)
                .map_or_else(String::new, Binding::label)
        })
        .unwrap_or_else(|| crate::ui::chrome::shortcut_text(text))
}
