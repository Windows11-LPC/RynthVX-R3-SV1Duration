use super::{
    audio::PluginAudioEngine, midi::VirtualMidiQueue, transport::HostTransportSnapshot,
};
use crate::model::Project;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, VecDeque},
    path::PathBuf,
    sync::{
        Arc, Mutex, RwLock,
        atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering},
    },
};

pub const DEFAULT_PLUGIN_WINDOW_WIDTH: u32 = 900;
pub const DEFAULT_PLUGIN_WINDOW_HEIGHT: u32 = 580;
pub const MIN_PLUGIN_WINDOW_WIDTH: u32 = 600;
pub const MIN_PLUGIN_WINDOW_HEIGHT: u32 = 400;
pub const MIN_PLUGIN_WINDOW_HEIGHT_CONDENSED: u32 = 300;
pub const MAX_PLUGIN_STEREO_BUSES: usize = 16;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum HostMode {
    #[default]
    Standalone,
    Vst3Instrument,
    Ara2Fx,
}

impl HostMode {
    pub fn is_plugin(self) -> bool {
        self != Self::Standalone
    }

    pub fn is_ara(self) -> bool {
        self == Self::Ara2Fx
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum PluginChannelLayout {
    #[default]
    MasterCombined = 0,
    MasterAspirationIsolated = 1,
    TrackCombined = 2,
    TrackAspirationIsolated = 3,
}

impl PluginChannelLayout {
    pub const ALL: [Self; 4] = [
        Self::MasterCombined,
        Self::MasterAspirationIsolated,
        Self::TrackCombined,
        Self::TrackAspirationIsolated,
    ];

    pub fn from_code(code: u32) -> Self {
        match code {
            1 => Self::MasterAspirationIsolated,
            2 => Self::TrackCombined,
            3 => Self::TrackAspirationIsolated,
            _ => Self::MasterCombined,
        }
    }

    pub fn code(self) -> u32 {
        self as u32
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::MasterCombined => "Master Combined",
            Self::MasterAspirationIsolated => "Master Aspiration Isolated",
            Self::TrackCombined => "Track Combined",
            Self::TrackAspirationIsolated => "Track Aspiration Isolated",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::MasterCombined => "Single stereo Master output (all tracks + aspiration combined)",
            Self::MasterAspirationIsolated => "Master stereo + Master Aspiration stereo (2 buses)",
            Self::TrackCombined => "Per-track stereo outputs (Output 1 .. Output 16)",
            Self::TrackAspirationIsolated => {
                "Per-track stereo + Aspiration stereo pairs (Output 1 .. Output 8 + Asp)"
            }
        }
    }

    pub fn per_track_routing(self) -> bool {
        matches!(self, Self::TrackCombined | Self::TrackAspirationIsolated)
    }

    pub fn max_track_outputs(self) -> usize {
        match self {
            Self::MasterCombined | Self::MasterAspirationIsolated => 1,
            Self::TrackCombined => MAX_PLUGIN_STEREO_BUSES,
            Self::TrackAspirationIsolated => MAX_PLUGIN_STEREO_BUSES / 2,
        }
    }

    pub fn active_bus_count(self) -> usize {
        match self {
            Self::MasterCombined => 1,
            Self::MasterAspirationIsolated => 2,
            Self::TrackCombined | Self::TrackAspirationIsolated => MAX_PLUGIN_STEREO_BUSES,
        }
    }

    pub fn output_slot_label(self, slot: usize) -> String {
        match self {
            Self::MasterCombined => "Master".into(),
            Self::MasterAspirationIsolated => "Master / Master Asp".into(),
            Self::TrackCombined => format!("Output {}", slot.min(15) + 1),
            Self::TrackAspirationIsolated => {
                let idx = slot.min(7) + 1;
                format!("Output {idx} (+Asp)")
            }
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostCapabilities {
    pub host_name: String,
    pub has_reaper_api: bool,
    pub has_fl_studio_host: bool,
    pub ara_enabled: bool,
}

impl HostCapabilities {
    pub fn is_fl_studio(&self) -> bool {
        self.has_fl_studio_host
            || self
                .host_name
                .to_ascii_lowercase()
                .contains("fl studio")
    }

    pub fn is_reaper(&self) -> bool {
        self.has_reaper_api
            || self.host_name.to_ascii_lowercase().contains("reaper")
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AraBridgeUiStatus {
    Disabled,
    Searching,
    Incomplete { reason: String },
    Connected { host_name: String, document_attached: bool, port: u16 },
}

impl Default for AraBridgeUiStatus {
    fn default() -> Self {
        Self::Searching
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AraTrackBinding {
    pub persistent_id: String,
    pub track_name: String,
    pub group_id: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AraRegionInfo {
    pub persistent_id: String,
    pub audio_source_id: String,
    pub group_id: String,
    pub start_seconds: f64,
    pub duration_seconds: f64,
    pub extracted_notes: usize,
    pub analyzing: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AraUiState {
    pub document_name: String,
    pub attached: bool,
    pub synced_group_ids: Vec<String>,
    pub selected_region_id: Option<String>,
    pub bindings: Vec<AraTrackBinding>,
    pub regions: Vec<AraRegionInfo>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionConfiguration {
    pub channel_layout: PluginChannelLayout,
    pub fl_link_enabled: bool,
    pub ara_bridge_enabled: bool,
    pub sync_tempo_with_host: bool,
    pub condensed_menu_bar: bool,
    #[serde(default)]
    pub track_output_buses: BTreeMap<String, usize>,
}

impl Default for SessionConfiguration {
    fn default() -> Self {
        Self {
            channel_layout: PluginChannelLayout::MasterCombined,
            fl_link_enabled: true,
            ara_bridge_enabled: true,
            sync_tempo_with_host: true,
            condensed_menu_bar: false,
            track_output_buses: BTreeMap::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginSavedState {
    pub version: u32,
    pub project_path: Option<String>,
    pub project_content: Option<String>,
    pub session_configuration: SessionConfiguration,
    pub plugin_window_state: String,
}

impl Default for PluginSavedState {
    fn default() -> Self {
        Self {
            version: 1,
            project_path: None,
            project_content: None,
            session_configuration: SessionConfiguration::default(),
            plugin_window_state: format!("{DEFAULT_PLUGIN_WINDOW_WIDTH} {DEFAULT_PLUGIN_WINDOW_HEIGHT}"),
        }
    }
}

impl PluginSavedState {
    pub fn window_size(&self) -> (u32, u32) {
        let mut parts = self.plugin_window_state.split_whitespace();
        let w = parts
            .next()
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(DEFAULT_PLUGIN_WINDOW_WIDTH);
        let min_h = if self.session_configuration.condensed_menu_bar {
            MIN_PLUGIN_WINDOW_HEIGHT_CONDENSED
        } else {
            MIN_PLUGIN_WINDOW_HEIGHT
        };
        let h = parts
            .next()
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(DEFAULT_PLUGIN_WINDOW_HEIGHT);
        (w.max(MIN_PLUGIN_WINDOW_WIDTH), h.max(min_h))
    }

    pub fn set_window_size(&mut self, width: u32, height: u32) {
        let min_h = if self.session_configuration.condensed_menu_bar {
            MIN_PLUGIN_WINDOW_HEIGHT_CONDENSED
        } else {
            MIN_PLUGIN_WINDOW_HEIGHT
        };
        let w = width.max(MIN_PLUGIN_WINDOW_WIDTH);
        let h = height.max(min_h);
        self.plugin_window_state = format!("{w} {h}");
    }

    pub fn saves_inside_host(&self) -> bool {
        self.project_path
            .as_deref()
            .is_none_or(|p| p.trim().is_empty())
    }
}

#[derive(Clone, Debug)]
pub enum HostCommand {
    MarkStateDirty,
    ResizeWindow(u32, u32),
    RequestHostPlayback(bool),
    RequestHostPlayhead(f64),
    RequestHostLoop(bool),
    RequestHostLoopRange(f64, f64),
    ChannelLayoutChanged(PluginChannelLayout),
    SaveModeChanged {
        save_inside_host: bool,
        external_path: Option<PathBuf>,
    },
    ToggleAraBridge(bool),
    ToggleFlLink(bool),
    ToggleSyncTempo(bool),
    RequestAraNoteReextract(String),
}

#[derive(Clone, Debug)]
pub enum UiBridgeEvent {
    LoadEmbeddedProject {
        json: String,
        external_path: Option<PathBuf>,
    },
    ExternalProjectMissing {
        missing_path: PathBuf,
    },
    ApplyProject(Box<Project>),
    HostTempoUpdated(HostTransportSnapshot),
    AraSelectionChanged {
        group_id: Option<String>,
        seek_seconds: Option<f64>,
    },
    ShowTempoUnavailableNotice,
}

/// Shared coordinator connecting the VST3 / ARA2 plugin runtime, real-time audio processor, and UI.
pub struct PluginHostBridge {
    pub mode: HostMode,
    pub capabilities: RwLock<HostCapabilities>,
    pub transport: RwLock<HostTransportSnapshot>,
    pub saved_state: RwLock<PluginSavedState>,
    pub ara_bridge_status: RwLock<AraBridgeUiStatus>,
    pub ara_ui: RwLock<AraUiState>,
    pub midi: VirtualMidiQueue,
    pub audio: PluginAudioEngine,
    pub latest_project_json: RwLock<Option<String>>,
    pub state_dirty: AtomicBool,
    host_playing: AtomicBool,
    transport_dirty: AtomicBool,
    last_transport_samples: AtomicI64,
    last_transport_music_bits: AtomicU64,
    commands: Mutex<VecDeque<HostCommand>>,
    ui_events: Mutex<VecDeque<UiBridgeEvent>>,
    pending_window_resize: Mutex<Option<(u32, u32)>>,
    repaint_hook: Mutex<Option<Box<dyn Fn() + Send + Sync>>>,
}

impl PluginHostBridge {
    pub fn standalone() -> Arc<Self> {
        Self::new(HostMode::Standalone)
    }

    pub fn new(mode: HostMode) -> Arc<Self> {
        let mut default_saved = PluginSavedState::default();
        if !mode.is_plugin() {
            default_saved.session_configuration.fl_link_enabled = false;
            default_saved.session_configuration.ara_bridge_enabled = false;
            default_saved.session_configuration.sync_tempo_with_host = false;
        }
        Arc::new(Self {
            mode,
            capabilities: RwLock::new(HostCapabilities {
                ara_enabled: mode.is_ara(),
                ..HostCapabilities::default()
            }),
            transport: RwLock::new(HostTransportSnapshot::default()),
            saved_state: RwLock::new(default_saved),
            ara_bridge_status: RwLock::new(if mode.is_ara() {
                AraBridgeUiStatus::Connected {
                    host_name: "ARA2 Host".into(),
                    document_attached: false,
                    port: 0,
                }
            } else {
                AraBridgeUiStatus::Searching
            }),
            ara_ui: RwLock::new(AraUiState::default()),
            midi: VirtualMidiQueue::new(),
            audio: PluginAudioEngine::new(),
            latest_project_json: RwLock::new(None),
            state_dirty: AtomicBool::new(false),
            host_playing: AtomicBool::new(false),
            transport_dirty: AtomicBool::new(false),
            last_transport_samples: AtomicI64::new(i64::MIN),
            last_transport_music_bits: AtomicU64::new(u64::MAX),
            commands: Mutex::new(VecDeque::new()),
            ui_events: Mutex::new(VecDeque::new()),
            pending_window_resize: Mutex::new(None),
            repaint_hook: Mutex::new(None),
        })
    }

    pub fn take_window_resize(&self) -> Option<(u32, u32)> {
        self.pending_window_resize
            .lock()
            .ok()
            .and_then(|mut s| s.take())
    }

    pub fn is_plugin(&self) -> bool {
        self.mode.is_plugin()
    }

    pub fn is_ara(&self) -> bool {
        self.mode.is_ara()
    }

    pub fn note_transport_from_audio(&self, snapshot: &HostTransportSnapshot) {
        let prev_playing = self.host_playing.swap(snapshot.playing, Ordering::AcqRel);
        let prev_samples = self
            .last_transport_samples
            .swap(snapshot.project_time_samples, Ordering::AcqRel);
        let music_bits = snapshot
            .project_time_music
            .map_or(u64::MAX, |q| q.to_bits());
        let prev_music = self
            .last_transport_music_bits
            .swap(music_bits, Ordering::AcqRel);
        if prev_playing != snapshot.playing
            || prev_samples != snapshot.project_time_samples
            || prev_music != music_bits
        {
            self.transport_dirty.store(true, Ordering::Release);
        }
    }

    pub fn is_host_playing(&self) -> bool {
        self.host_playing.load(Ordering::Acquire)
    }

    pub fn take_transport_dirty(&self) -> bool {
        self.transport_dirty.swap(false, Ordering::AcqRel)
    }

    pub fn set_repaint_hook(&self, hook: Option<Box<dyn Fn() + Send + Sync>>) {
        if let Ok(mut slot) = self.repaint_hook.lock() {
            *slot = hook;
        }
    }

    pub fn request_repaint(&self) {
        if let Ok(slot) = self.repaint_hook.lock()
            && let Some(hook) = slot.as_ref()
        {
            hook();
        }
    }

    pub fn push_command(&self, cmd: HostCommand) {
        if let HostCommand::ResizeWindow(w, h) = cmd {
            if let Ok(mut slot) = self.pending_window_resize.lock() {
                *slot = Some((w, h));
            }
            self.state_dirty.store(true, Ordering::Release);
            self.request_repaint();
            return;
        }
        if matches!(
            cmd,
            HostCommand::MarkStateDirty
                | HostCommand::ChannelLayoutChanged(_)
                | HostCommand::SaveModeChanged { .. }
        ) {
            self.state_dirty.store(true, Ordering::Release);
        }
        if let Ok(mut queue) = self.commands.lock() {
            queue.push_back(cmd);
        }
    }

    pub fn drain_commands(&self) -> Vec<HostCommand> {
        self.commands
            .lock()
            .map(|mut q| q.drain(..).collect())
            .unwrap_or_default()
    }

    pub fn push_ui_event(&self, event: UiBridgeEvent) {
        if let Ok(mut queue) = self.ui_events.lock() {
            queue.push_back(event);
        }
        self.request_repaint();
    }

    pub fn drain_ui_events(&self) -> Vec<UiBridgeEvent> {
        self.ui_events
            .lock()
            .map(|mut q| q.drain(..).collect())
            .unwrap_or_default()
    }

    pub fn has_pending_ui_events(&self) -> bool {
        self.ui_events.lock().is_ok_and(|q| !q.is_empty())
    }

    pub fn channel_layout(&self) -> PluginChannelLayout {
        self.saved_state
            .read()
            .map_or(PluginChannelLayout::MasterCombined, |s| {
                s.session_configuration.channel_layout
            })
    }

    pub fn set_channel_layout(&self, layout: PluginChannelLayout) {
        if let Ok(mut state) = self.saved_state.write() {
            state.session_configuration.channel_layout = layout;
        }
        self.audio.set_channel_layout(layout);
        self.push_command(HostCommand::ChannelLayoutChanged(layout));
    }

    pub fn saves_inside_host(&self) -> bool {
        self.saved_state
            .read()
            .map_or(true, |s| s.saves_inside_host())
    }

    pub fn external_project_path(&self) -> Option<PathBuf> {
        self.saved_state.read().ok().and_then(|s| {
            s.project_path
                .as_deref()
                .map(str::trim)
                .filter(|p| !p.is_empty())
                .map(PathBuf::from)
        })
    }

    pub fn update_project_cache(&self, project: &Project) {
        if !self.is_plugin() {
            return;
        }
        if let Ok(bytes) = crate::storage::encode_rvp_bytes(project)
            && let Ok(text) = String::from_utf8(bytes)
        {
            if let Ok(mut cached) = self.latest_project_json.write() {
                *cached = Some(text.clone());
            }
            if let Ok(mut saved) = self.saved_state.write()
                && saved.saves_inside_host()
            {
                saved.project_content = Some(text);
            }
        }
        self.state_dirty.store(true, Ordering::Release);
    }

    pub fn serialize_state_json(&self, fallback_project: Option<&Project>) -> Result<Vec<u8>, String> {
        let mut snapshot = self
            .saved_state
            .read()
            .map_err(|_| "Plugin state lock poisoned".to_string())?
            .clone();
        if snapshot.saves_inside_host() {
            if snapshot.project_content.is_none() {
                if let Some(cached) = self.latest_project_json.read().ok().and_then(|c| c.clone()) {
                    snapshot.project_content = Some(cached);
                } else if let Some(project) = fallback_project {
                    let bytes = crate::storage::encode_rvp_bytes(project)?;
                    snapshot.project_content = Some(String::from_utf8(bytes).map_err(|e| e.to_string())?);
                }
            }
        } else {
            snapshot.project_content = None;
        }
        serde_json::to_vec(&snapshot).map_err(|e| e.to_string())
    }

    pub fn restore_state_json(&self, raw: &[u8]) -> Result<(), String> {
        if raw.is_empty() {
            return Ok(());
        }
        let mut parsed: PluginSavedState =
            serde_json::from_slice(raw).map_err(|e| format!("Invalid plugin state JSON: {e}"))?;
        if self.capabilities.read().is_ok_and(|c| c.is_fl_studio())
            && parsed.session_configuration.fl_link_enabled
        {
            parsed.session_configuration.sync_tempo_with_host = true;
        }
        let layout = parsed.session_configuration.channel_layout;
        let project_path = parsed
            .project_path
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(PathBuf::from);
        let embedded = parsed.project_content.clone();

        if let Ok(mut saved) = self.saved_state.write() {
            *saved = parsed;
        }
        self.audio.set_channel_layout(layout);

        if let Some(ext_path) = project_path {
            match std::fs::read_to_string(&ext_path) {
                Ok(text) => {
                    if let Ok(mut cached) = self.latest_project_json.write() {
                        *cached = Some(text.clone());
                    }
                    self.push_ui_event(UiBridgeEvent::LoadEmbeddedProject {
                        json: text,
                        external_path: Some(ext_path),
                    });
                }
                Err(_) => {
                    self.push_ui_event(UiBridgeEvent::ExternalProjectMissing {
                        missing_path: ext_path,
                    });
                }
            }
        } else if let Some(json) = embedded {
            if let Ok(mut cached) = self.latest_project_json.write() {
                *cached = Some(json.clone());
            }
            self.push_ui_event(UiBridgeEvent::LoadEmbeddedProject {
                json,
                external_path: None,
            });
        }
        Ok(())
    }

    pub fn is_group_ara_synced(&self, group_id: &str) -> bool {
        if !self.is_plugin() {
            return false;
        }
        self.ara_ui
            .read()
            .is_ok_and(|ara| ara.synced_group_ids.iter().any(|id| id == group_id))
    }

    pub fn is_tempo_sync_forced_by_link(&self) -> bool {
        if !self.is_plugin() {
            return false;
        }
        let fl_linked = self.capabilities.read().is_ok_and(|c| c.is_fl_studio())
            && self
                .saved_state
                .read()
                .is_ok_and(|s| s.session_configuration.fl_link_enabled);
        let ara_attached = (self.is_ara() && self.ara_ui.read().is_ok_and(|a| a.attached))
            || matches!(
                self.ara_bridge_status.read().ok().as_deref(),
                Some(AraBridgeUiStatus::Connected {
                    document_attached: true,
                    ..
                })
            );
        fl_linked || ara_attached
    }

    pub fn effective_sync_tempo_with_host(&self) -> bool {
        if !self.is_plugin() {
            return false;
        }
        self.is_tempo_sync_forced_by_link()
            || self
                .saved_state
                .read()
                .is_ok_and(|s| s.session_configuration.sync_tempo_with_host)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standalone_never_locks_tempo_or_ara_link() {
        let host = PluginHostBridge::standalone();
        assert!(!host.is_plugin());
        assert!(!host.is_tempo_sync_forced_by_link());
        assert!(!host.effective_sync_tempo_with_host());
        assert!(!host.is_group_ara_synced("any"));
    }

    #[test]
    fn plugin_defaults_sync_tempo_with_host() {
        let vst = PluginHostBridge::new(HostMode::Vst3Instrument);
        assert!(vst.is_plugin());
        assert!(vst.effective_sync_tempo_with_host());
    }

    #[test]
    fn default_plugin_window_fits_all_sidebar_buttons() {
        // Menu(27) + transport(44) + status(23) + gap(4) = 98 chrome px;
        // 9 vocal tool-rail buttons (9*36 + 6*12 + 37 + 12 + 23 padding) = 468 workspace px -> 566 min total.
        assert!(DEFAULT_PLUGIN_WINDOW_HEIGHT >= 566);
    }
}
