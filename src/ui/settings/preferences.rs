use eframe::egui::Context;
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub editor: super::editor::EditorPreferences,
    pub shortcuts: crate::ui::shortcuts::Shortcuts,
    pub language: crate::i18n::Language,
    pub graphics_backend: super::GraphicsBackend,
    pub zoom: f32,
    pub default_instrument_track: bool,
    pub agent_bridge: bool,
    pub synthesis_logging: bool,
    pub show_status_bar: bool,
    pub control_hints: bool,
    pub contextual_tooltips: bool,
    pub snap_graph_points: bool,
    pub graph_coordinate_entry: bool,
    pub lane_note_automation_paste: bool,
    pub r2_compatibility_tip_seen: bool,
    pub render_failure_tip_suppressed: bool,
    pub compact_resource_cards: bool,
    pub instrument_articulation_grid: bool,
    pub show_silence_indicators: bool,
    pub prevent_note_overlap_drag: bool,
    pub prevent_note_overlap_resize: bool,
    pub show_rendering_animation: bool,
    pub render_threads: usize,
    pub render_cache_location: Option<std::path::PathBuf>,
    pub render_cache_max_gb: usize,
    pub render_cache_level: crate::synthesis::disk_cache::RenderCacheLevel,
    pub live_preview_max_notes: usize,
    pub live_preview_max_quarters: usize,
    pub theme: crate::ui::theme::Palette,
    /// Name of the built-in or custom theme the palette was last picked from.
    pub theme_preset: String,
    pub display_background_image: bool,
    pub background_transparency: f32,
    pub metronome: bool,
    pub return_on_pause: bool,
    pub looping: bool,
    pub follow_playhead: bool,
    pub follow_playhead_continuous: bool,
    pub follow_note_groups: bool,
    pub sync_note_parameters: bool,
    pub auto_detect_tempo: bool,
    pub ornament_model: Option<std::path::PathBuf>,
    pub ornament_attack_tendency: f32,
    pub ornament_release_tendency: f32,
    pub smart_quantization_simplicity: f32,
    pub short_silence_threshold_index: usize,
    pub trace_pitch_sensitivity: f32,
    /// Experimental GAME and TIFA transcription tools.
    pub alignment: crate::audio_analysis::alignment::Settings,
    pub rocoflex: crate::synthesis::rocoflex::Settings,
    pub audio: crate::synthesis::audio::output::OutputSettings,
    /// Standalone MIDI input port name; empty when MIDI input is off.
    pub midi_input: String,
    /// Plugin MIDI input port name override (`None` defaults to host DAW virtual MIDI).
    pub plugin_midi_input: Option<String>,
    pub recording_quantization: crate::midi::recording::Quantization,
    pub recording_overwrite: bool,
    pub recent_projects: Vec<std::path::PathBuf>,
    /// Set once the first-open setup prompt is finished or skipped.
    pub setup_complete: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            editor: Default::default(),
            shortcuts: Default::default(),
            language: Default::default(),
            graphics_backend: super::GraphicsBackend::platform_default(),
            zoom: 1.0,
            default_instrument_track: false,
            agent_bridge: false,
            synthesis_logging: false,
            show_status_bar: true,
            control_hints: false,
            contextual_tooltips: true,
            snap_graph_points: false,
            graph_coordinate_entry: false,
            lane_note_automation_paste: false,
            r2_compatibility_tip_seen: false,
            render_failure_tip_suppressed: false,
            compact_resource_cards: false,
            instrument_articulation_grid: false,
            show_silence_indicators: true,
            prevent_note_overlap_drag: true,
            prevent_note_overlap_resize: true,
            show_rendering_animation: true,
            render_threads: 0,
            render_cache_location: None,
            render_cache_max_gb: crate::synthesis::disk_cache::DEFAULT_CACHE_MAX_GB,
            render_cache_level: crate::synthesis::disk_cache::RenderCacheLevel::All,
            live_preview_max_notes: 8,
            live_preview_max_quarters: 8,
            theme: crate::ui::theme::Palette::DEFAULT,
            theme_preset: crate::ui::theme::library::DEFAULT_PRESET.into(),
            display_background_image: true,
            background_transparency: 0.5,
            metronome: false,
            return_on_pause: true,
            looping: false,
            follow_playhead: true,
            follow_playhead_continuous: false,
            follow_note_groups: false,
            sync_note_parameters: false,
            auto_detect_tempo: false,
            ornament_model: None,
            ornament_attack_tendency: 80.0,
            ornament_release_tendency: 80.0,
            smart_quantization_simplicity: 0.0,
            short_silence_threshold_index: crate::editor::DEFAULT_SILENCE_THRESHOLD_INDEX,
            trace_pitch_sensitivity: 0.5,
            alignment: Default::default(),
            rocoflex: Default::default(),
            audio: Default::default(),
            midi_input: String::new(),
            plugin_midi_input: None,
            recording_quantization: Default::default(),
            recording_overwrite: false,
            recent_projects: Vec::new(),
            setup_complete: false,
        }
    }
}

pub const RECENT_LIMIT: usize = 20;

impl Preferences {
    pub fn active_midi_input(&self, is_plugin: bool) -> &str {
        if is_plugin {
            self.plugin_midi_input
                .as_deref()
                .unwrap_or(crate::plugin::VIRTUAL_MIDI_PORT)
        } else if self.midi_input == crate::plugin::VIRTUAL_MIDI_PORT {
            ""
        } else {
            &self.midi_input
        }
    }

    pub fn set_active_midi_input(&mut self, is_plugin: bool, port: String) {
        if is_plugin {
            self.plugin_midi_input = Some(port);
        } else if port == crate::plugin::VIRTUAL_MIDI_PORT {
            self.midi_input.clear();
        } else {
            self.midi_input = port;
        }
    }

    /// Moves `path` to the front of the recent project list, dropping duplicates.
    pub fn remember_project(&mut self, path: &Path) {
        let path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        self.recent_projects.retain(|p| p != &path);
        self.recent_projects.insert(0, path);
        self.recent_projects.truncate(RECENT_LIMIT);
    }
    pub fn load(path: &Path) -> Result<Self, String> {
        let mut value: Self = rynthvx::settings_store::load_with_repair(
            path, rynthvx::settings_store::recover_fields::<Self>,
        )
            .map_err(|_| crate::lformat!(
                "Your interface settings could not be opened. Temporary defaults are in use. Your saved file has been kept and will not be overwritten.\n\nSettings file: {}",
                path.display()
            ))?;
        if !value.zoom.is_finite() || !(0.25..=2.0).contains(&value.zoom) {
            value.zoom = Self::default().zoom;
        }
        if !value.background_transparency.is_finite() || !(0.0..=1.0).contains(&value.background_transparency) {
            value.background_transparency = Self::default().background_transparency;
        }
        if !value.smart_quantization_simplicity.is_finite()
            || !(-5.0..=5.0).contains(&value.smart_quantization_simplicity)
        {
            value.smart_quantization_simplicity = Self::default().smart_quantization_simplicity;
        }
        for tendency in [&mut value.ornament_attack_tendency, &mut value.ornament_release_tendency] {
            if !tendency.is_finite() || !(50.0..=150.0).contains(tendency) {
                *tendency = 80.0;
            }
        }
        value.render_threads = value.render_threads.min(crate::synthesis::disk_cache::MAX_RENDER_THREADS);
        value.editor.horizontal_scroll_speed = if value.editor.horizontal_scroll_speed.is_finite() {
            value.editor.horizontal_scroll_speed.clamp(0.25, 4.0)
        } else {
            1.0
        };
        value.render_cache_max_gb = value.render_cache_max_gb.min(crate::synthesis::disk_cache::MAX_CACHE_GB_SLIDER);
        value.live_preview_max_notes = value.live_preview_max_notes.clamp(1, 16);
        value.live_preview_max_quarters = value.live_preview_max_quarters.clamp(1, 16);
        if value
            .render_cache_location
            .as_ref()
            .is_some_and(|p| p.as_os_str().is_empty())
        {
            value.render_cache_location = None;
        }
        if value.midi_input == crate::plugin::VIRTUAL_MIDI_PORT {
            value.midi_input.clear();
        }
        Ok(value)
    }

    pub fn apply(&self, ctx: &Context) {
        crate::i18n::set_language(self.language);
        ctx.set_zoom_factor(self.zoom);
        crate::ui::theme::apply(ctx, self.theme);
        ctx.style_mut_of(eframe::egui::Theme::Dark, |style| {
            style.explanation_tooltips = self.control_hints
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_clamps_rendering_bounds() {
        let dir = std::env::temp_dir().join(format!("rynthvx-prefs-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("preferences.json");
        std::fs::write(
            &path,
            br#"{"render_threads":999,"render_cache_max_gb":9999,"live_preview_max_notes":0,"live_preview_max_quarters":99}"#,
        )
        .unwrap();
        let prefs = Preferences::load(&path).unwrap();
        assert_eq!(prefs.render_threads, 32);
        assert_eq!(prefs.render_cache_max_gb, 500);
        assert_eq!(prefs.live_preview_max_notes, 1);
        assert_eq!(prefs.live_preview_max_quarters, 16);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn standalone_sanitizes_plugin_virtual_midi_port() {
        let dir = std::env::temp_dir().join(format!("rynthvx-prefs-midi-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("preferences.json");
        std::fs::write(&path, r#"{"midi_input":"Plugin Virtual Device"}"#).unwrap();
        let prefs = Preferences::load(&path).unwrap();
        assert_eq!(prefs.midi_input, "");
        assert_eq!(prefs.active_midi_input(false), "");
        assert_eq!(prefs.active_midi_input(true), crate::plugin::VIRTUAL_MIDI_PORT);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
