use super::App;
use crate::{
    editor::Editor,
    model::beats,
    plugin::{
        AraBridgeUiStatus, DEFAULT_PLUGIN_WINDOW_HEIGHT, DEFAULT_PLUGIN_WINDOW_WIDTH,
        HostCommand, PluginHostBridge, UiBridgeEvent, sync_time_axis_from_host,
    },
    storage, ui,
};
use eframe::egui::*;
use std::sync::Arc;

impl App {
    pub fn tick_plugin_background(&mut self) {
        let ctx = self.context.clone();
        self.poll_plugin_host(&ctx);
        self.poll_open_dialog();
        self.synthesis.sync_mixer(&self.editor.project);
        if let Some(rev) = self.editor.sync_revision(
            self.preferences.live_preview_max_notes,
            self.preferences.live_preview_max_quarters,
        ) {
            self.synthesis.sync_project(&self.editor.project, rev);
        }
        if let Ok(t) = self.host.transport.try_read() {
            let pos = t.effective_seconds(&self.editor.project.time);
            self.synthesis.sync_transport(t.playing, pos, false);
        }
        self.synthesis.poll();
        self.sync_plugin_project_state();
    }

    pub(crate) fn poll_plugin_host(&mut self, ctx: &Context) {
        if !self.host.is_plugin() {
            return;
        }
        for event in self.host.drain_ui_events() {
            match event {
                UiBridgeEvent::LoadEmbeddedProject {
                    json,
                    external_path,
                } => {
                    match storage::decode_rvp_bytes(json.as_bytes()) {
                        Ok(loaded) => {
                            self.apply_loaded_project(loaded.project, external_path, false);
                            self.missing_external_project = None;
                            self.status = crate::i18n::t("Plugin project restored").into();
                        }
                        Err(err) => {
                            self.error = Some(crate::lformat!(
                                "Failed to restore host plugin project: {err}"
                            ));
                        }
                    }
                }
                UiBridgeEvent::ExternalProjectMissing { missing_path } => {
                    self.missing_external_project = Some(missing_path);
                }
                UiBridgeEvent::ApplyProject(project) => {
                    let keep_position = self.editor.transport.position;
                    let path = self.path.clone();
                    self.apply_loaded_project(*project, path, false);
                    self.editor.transport.position = keep_position;
                    self.status = crate::i18n::t("ARA project synchronized").into();
                }
                UiBridgeEvent::HostTempoUpdated(snapshot) => {
                    self.apply_host_tempo_if_enabled(&snapshot);
                }
                UiBridgeEvent::AraSelectionChanged {
                    group_id,
                    seek_seconds,
                } => {
                    if let Some(gid) = group_id {
                        self.focus_ara_group(&gid);
                    }
                    if let Some(sec) = seek_seconds {
                        self.editor.transport.position =
                            self.editor.project.time.position_at(sec.max(0.0));
                    }
                }
                UiBridgeEvent::ShowTempoUnavailableNotice => {
                    self.status = crate::i18n::t("No tempo information available.").into();
                }
            }
        }

        // Continuously synchronize DAW transport state and host tempo/meter when enabled.
        let transport_snapshot = self.host.transport.read().ok().map(|t| t.clone());
        if let Some(snapshot) = transport_snapshot {
            self.apply_host_tempo_if_enabled(&snapshot);
            self.host.audio.set_time_axis(&self.editor.project.time);
            let host_ticks = self
                .editor
                .project
                .time
                .position_at(snapshot.effective_seconds(&self.editor.project.time))
                .max(0);
            if snapshot.playing {
                self.editor.transport.sync_host(true, host_ticks);
                ctx.request_repaint_after(std::time::Duration::from_millis(16));
            } else if self.host_was_playing {
                self.editor.transport.sync_host(false, host_ticks);
            } else if self.is_host_transport_linked()
                && self.last_host_ticks != Some(host_ticks)
                && !self.editor.transport.playing
            {
                self.editor.transport.position = host_ticks;
            }
            self.last_host_ticks = Some(host_ticks);
            self.host_was_playing = snapshot.playing;
        }
    }

    pub(crate) fn sync_plugin_project_state(&mut self) {
        if !self.host.is_plugin() {
            return;
        }
        let revision = self.editor.revision;
        if self.last_synced_plugin_revision != Some(revision) {
            self.last_synced_plugin_revision = Some(revision);
            let snapshot = self.project_for_save();
            self.host.update_project_cache(&snapshot);
        }
    }

    fn apply_host_tempo_if_enabled(&mut self, snapshot: &crate::plugin::HostTransportSnapshot) {
        if self.host.effective_sync_tempo_with_host()
            && sync_time_axis_from_host(&mut self.editor.project, snapshot)
        {
            self.last_synced_plugin_revision = None;
        }
    }

    pub fn set_fl_link_enabled(&mut self, enabled: bool) {
        if let Ok(mut saved) = self.host.saved_state.write() {
            saved.session_configuration.fl_link_enabled = enabled;
            if enabled {
                saved.session_configuration.sync_tempo_with_host = true;
            }
        }
        self.host.push_command(HostCommand::ToggleFlLink(enabled));
        if enabled {
            self.host.push_command(HostCommand::ToggleSyncTempo(true));
        }
        self.host.push_command(HostCommand::MarkStateDirty);
        if enabled
            && let Some(snapshot) = self.host.transport.read().ok().map(|t| t.clone())
        {
            self.apply_host_tempo_if_enabled(&snapshot);
        }
    }

    fn focus_ara_group(&mut self, group_id: &str) {
        for track in &self.editor.project.tracks {
            if track.main_ref.group_id == group_id {
                let id = track.id;
                let ref_id = track.main_ref.id;
                self.editor.select_track(id);
                self.editor.reference = Some(ref_id);
                break;
            } else if let Some(gr) = track.groups.iter().find(|g| g.group_id == group_id) {
                let id = track.id;
                let ref_id = gr.id;
                self.editor.select_track(id);
                self.editor.reference = Some(ref_id);
                break;
            }
        }
    }

    pub fn save_inside_host(&mut self) {
        self.commit_lyric();
        self.editor.finish();
        let project = self.project_for_save();
        if let Ok(mut saved) = self.host.saved_state.write() {
            saved.project_path = None;
        }
        self.path = None;
        self.host.update_project_cache(&project);
        self.host.push_command(HostCommand::SaveModeChanged {
            save_inside_host: true,
            external_path: None,
        });
        self.editor.mark_saved();
        self.status = crate::i18n::t("Project saved inside host session").into();
    }

    pub fn save_to_external_file(&mut self) -> bool {
        self.commit_lyric();
        self.editor.finish();
        let project = self.project_for_save();
        self.host.update_project_cache(&project);
        let initial_name = self
            .path
            .as_deref()
            .and_then(|p| p.file_stem())
            .and_then(|n| n.to_str())
            .unwrap_or(crate::i18n::t("untitled"))
            .to_owned();
        let initial_dir = self
            .path
            .as_deref()
            .and_then(|p| p.parent())
            .map(std::path::Path::to_path_buf);
        let title = crate::i18n::t("Save to External File");
        let mut dialog = rfd::FileDialog::new()
            .set_title(title)
            .add_filter("RynthVX Project (*.rvp)", &["rvp"])
            .set_file_name(&initial_name);
        if let Some(parent) = initial_dir {
            dialog = dialog.set_directory(parent);
        }
        let Some(target) = dialog.save_file() else {
            return false;
        };
        self.finish_save_to_external_file(target)
    }

    pub(crate) fn finish_save_to_external_file(&mut self, mut target: std::path::PathBuf) -> bool {
        self.commit_lyric();
        self.editor.finish();
        let project = self.project_for_save();
        if target.extension().is_none_or(|e| e.is_empty()) {
            target.set_extension("rvp");
        }
        match storage::save(&target, &project) {
            Ok(()) => {
                if let Ok(mut saved) = self.host.saved_state.write() {
                    saved.project_path = Some(target.to_string_lossy().into_owned());
                    saved.project_content = None;
                }
                self.path = Some(target.clone());
                self.preferences.remember_project(&target);
                self.editor.mark_saved();
                self.host.push_command(HostCommand::SaveModeChanged {
                    save_inside_host: false,
                    external_path: Some(target),
                });
                self.status = crate::i18n::t("Project saved to external file").into();
                true
            }
            Err(err) => {
                self.error = Some(err);
                false
            }
        }
    }

    pub fn reload_external_project(&mut self) {
        if let Some(ext_path) = self.host.external_project_path() {
            match storage::load_with_meta(&ext_path) {
                Ok(loaded) => {
                    self.apply_loaded_project(loaded.project, Some(ext_path.to_path_buf()), false);
                    self.status = crate::i18n::t("Project reloaded").into();
                }
                Err(err) => {
                    self.error = Some(err);
                }
            }
        } else if let Some(json) = self
            .host
            .latest_project_json
            .read()
            .ok()
            .and_then(|j| j.clone())
        {
            match storage::decode_rvp_bytes(json.as_bytes()) {
                Ok(loaded) => {
                    self.apply_loaded_project(loaded.project, None, false);
                    self.status = crate::i18n::t("Project reloaded").into();
                }
                Err(err) => {
                    self.error = Some(err);
                }
            }
        }
    }

    pub fn reset_plugin_window_size(&self) {
        if let Ok(mut saved) = self.host.saved_state.write() {
            saved.set_window_size(DEFAULT_PLUGIN_WINDOW_WIDTH, DEFAULT_PLUGIN_WINDOW_HEIGHT);
        }
        self.host.push_command(HostCommand::ResizeWindow(
            DEFAULT_PLUGIN_WINDOW_WIDTH,
            DEFAULT_PLUGIN_WINDOW_HEIGHT,
        ));
        self.host.push_command(HostCommand::MarkStateDirty);
    }

    pub fn toggle_sync_tempo_with_host(&mut self) {
        if self.host.is_tempo_sync_forced_by_link() {
            if let Ok(mut saved) = self.host.saved_state.write() {
                saved.session_configuration.sync_tempo_with_host = true;
            }
            if let Some(snapshot) = self.host.transport.read().ok().map(|t| t.clone()) {
                self.apply_host_tempo_if_enabled(&snapshot);
            }
            return;
        }
        let has_tempo = self
            .host
            .transport
            .read()
            .is_ok_and(|t| t.has_tempo_info());
        let next = if let Ok(mut saved) = self.host.saved_state.write() {
            let v = !saved.session_configuration.sync_tempo_with_host;
            saved.session_configuration.sync_tempo_with_host = v;
            v
        } else {
            return;
        };
        self.host.push_command(HostCommand::ToggleSyncTempo(next));
        self.host.push_command(HostCommand::MarkStateDirty);
        if next {
            if !has_tempo {
                self.status = crate::i18n::t("No tempo information available.").into();
            } else if let Some(snapshot) = self.host.transport.read().ok().map(|t| t.clone()) {
                self.apply_host_tempo_if_enabled(&snapshot);
            }
        }
    }

    pub fn plugin_dialogs(&mut self, ctx: &Context) {
        if let Some(missing_path) = self.missing_external_project.clone() {
            let message = crate::lformat!(
                "Failed to locate externally saved project file at '{}'",
                missing_path.display()
            );
            let choice = ui::prompt::confirm(
                ctx,
                "missing-external-project",
                crate::i18n::t("Missing Project File"),
                &message,
                crate::i18n::t("Ignore"),
                crate::i18n::t("Manually Relocate"),
                false,
            );
            match choice {
                Some(false) => {
                    self.missing_external_project = None;
                    if let Ok(mut saved) = self.host.saved_state.write() {
                        saved.project_path = None;
                    }
                    self.path = None;
                    self.host.push_command(HostCommand::MarkStateDirty);
                }
                Some(true) => {
                    if let Some(picked) = rfd::FileDialog::new()
                        .set_title(crate::i18n::t("Relocate Project File"))
                        .add_filter("RynthVX Project (*.rvp)", &["rvp"])
                        .pick_file()
                    {
                        self.missing_external_project = None;
                        self.finish_save_to_external_file(picked);
                        self.reload_external_project();
                    }
                }
                _ => {}
            }
        }

        if self.ara_bridge_dialog && self.host.is_ara() {
            let ara_ui = self.host.ara_ui.read().ok().map(|a| a.clone()).unwrap_or_default();
            let mut open = true;
            Window::new(crate::i18n::t("ARA2 Document"))
                .collapsible(false)
                .resizable(true)
                .default_width(420.0)
                .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
                .open(&mut open)
                .show(ctx, |ui| {
                    ui.label(crate::lformat!("Document: {}", ara_ui.document_name));
                    ui.label(
                        RichText::new(if ara_ui.attached {
                            crate::i18n::t("Status: Attached to DAW ARA2 Document Controller")
                        } else {
                            crate::i18n::t("Status: Pending ARA2 bind")
                        })
                        .small()
                        .weak(),
                    );
                    ui.separator();
                    if ara_ui.regions.is_empty() {
                        ui.label(RichText::new(crate::i18n::t("No ARA regions assigned yet.")).weak());
                    } else {
                        for reg in &ara_ui.regions {
                            ui.horizontal(|ui| {
                                ui.label(format!(
                                    "{} ({:.2}s + {:.2}s) — {} notes",
                                    reg.persistent_id,
                                    reg.start_seconds,
                                    reg.duration_seconds,
                                    reg.extracted_notes
                                ));
                                if reg.analyzing {
                                    ui.label(RichText::new(crate::i18n::t("Analyzing...")).small());
                                } else if ui.small_button(crate::i18n::t("Re-extract")).clicked() {
                                    self.host.push_command(HostCommand::RequestAraNoteReextract(
                                        reg.group_id.clone(),
                                    ));
                                }
                            });
                        }
                    }
                });
            if !open {
                self.ara_bridge_dialog = false;
            }
        } else if self.ara_bridge_dialog
            && !self.host.capabilities.read().is_ok_and(|c| c.is_fl_studio())
        {
            let status = self
                .host
                .ara_bridge_status
                .read()
                .map(|s| s.clone())
                .unwrap_or_default();
            let mut enabled = self
                .host
                .saved_state
                .read()
                .is_ok_and(|s| s.session_configuration.ara_bridge_enabled);
            let mut open = true;
            Window::new(crate::i18n::t("ARA Bridge Link"))
                .collapsible(false)
                .resizable(false)
                .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
                .open(&mut open)
                .show(ctx, |ui| {
                    ui.set_min_width(360.0);
                    let status_text = match &status {
                        AraBridgeUiStatus::Disabled => crate::i18n::t("Disabled").to_owned(),
                        AraBridgeUiStatus::Searching => {
                            crate::i18n::t("Searching for RynthVX ARA plugin on localhost...").to_owned()
                        }
                        AraBridgeUiStatus::Incomplete { reason } => {
                            crate::lformat!("Incomplete ARA Bridge: {reason}")
                        }
                        AraBridgeUiStatus::Connected {
                            host_name,
                            document_attached,
                            port,
                        } => crate::lformat!(
                            "Connected to {} (port {}, document {})",
                            host_name,
                            port,
                            if *document_attached {
                                "attached"
                            } else {
                                "pending"
                            }
                        ),
                    };
                    ui.label(status_text);
                    ui.add_space(6.0);
                    if ui
                        .checkbox(&mut enabled, crate::i18n::t("Enable ARA Bridge Link"))
                        .changed()
                    {
                        if let Ok(mut saved) = self.host.saved_state.write() {
                            saved.session_configuration.ara_bridge_enabled = enabled;
                        }
                        self.host.push_command(HostCommand::ToggleAraBridge(enabled));
                        self.host.push_command(HostCommand::MarkStateDirty);
                    }
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(crate::i18n::t(
                            "Insert RynthVX ARA on a DAW audio track to share host tempo, timeline and transport with this instrument.",
                        ))
                        .small()
                        .weak(),
                    );
                });
            if !open {
                self.ara_bridge_dialog = false;
            }
        }
    }

    pub(crate) fn apply_loaded_project_state(
        &mut self,
        project: crate::model::Project,
        path: Option<std::path::PathBuf>,
        remember_recent: bool,
    ) {
        self.scripts.stop();
        self.language_detection = Default::default();
        self.editor = Editor::new(project);
        self.restore_transport_choices();
        self.synthesis.reset_project();
        self.rocoflex.clear();
        if let Some(p) = &path
            && remember_recent
        {
            self.preferences.remember_project(p);
        }
        self.path = path;
        self.gesture = None;
        self.piano_anchor = ui::piano::AnchorSelection::default();
        self.parameter_lane = Default::default();
        self.phoneme_focus = None;
        self.group_gesture = None;
        self.audio_drag = None;
        self.audio_import = None;
        self.view_pan = ui::view_pan::ViewPan::default();
        self.rename = None;
        self.time_edit = None;
        self.seek_measure = None;
        self.bpm_edit = None;
        self.lyric = None;
        self.fill_lyrics = None;
        self.modify_dialog = None;
        let reference = self.editor.active_ref();
        let first = reference.and_then(|r| {
            self.editor.notes().iter().find_map(|n| {
                r.note_range(n)
                    .map(|(start, _)| (start, n.pitch + r.pitch_offset))
            })
        });
        self.view.piano.start = beats(first.map_or_else(
            || reference.map_or(0, |r| r.blick_absolute_begin),
            |(start, _)| start,
        ))
        .floor()
        .max(0.0);
        if let Some((_, pitch)) = first {
            self.view.top_pitch = (pitch + 9).clamp(12, 127) as f32;
        }
    }

    pub(crate) fn is_host_transport_linked(&self) -> bool {
        if !self.host.is_plugin() {
            return false;
        }
        let ara_attached = self.host.is_ara()
            || matches!(
                self.host.ara_bridge_status.read().ok().as_deref(),
                Some(AraBridgeUiStatus::Connected {
                    document_attached: true,
                    ..
                })
            );
        let fl_linked = self
            .host
            .capabilities
            .read()
            .is_ok_and(|c| c.is_fl_studio())
            && self
                .host
                .saved_state
                .read()
                .is_ok_and(|s| s.session_configuration.fl_link_enabled);
        let reaper_linked = self.host.capabilities.read().is_ok_and(|c| c.is_reaper());
        ara_attached || fl_linked || reaper_linked
    }

    pub(crate) fn plugin_requests_host_play_toggle(&self) -> bool {
        if self.is_host_transport_linked() {
            let playing = self
                .host
                .transport
                .read()
                .is_ok_and(|t| t.playing);
            self.host
                .push_command(HostCommand::RequestHostPlayback(!playing));
            true
        } else {
            false
        }
    }

    pub(crate) fn plugin_seek_to(&self, seconds: f64) {
        if self.is_host_transport_linked() {
            self.host
                .push_command(HostCommand::RequestHostPlayhead(seconds.max(0.0)));
        }
    }

    pub(crate) fn plugin_set_loop(&self, enabled: bool) {
        if self.is_host_transport_linked() {
            self.host.push_command(HostCommand::RequestHostLoop(enabled));
        }
    }
}

pub fn create_plugin_host(mode: crate::plugin::HostMode) -> Arc<PluginHostBridge> {
    PluginHostBridge::new(mode)
}
