use crate::{
    bridge::AraBridgeClient,
    host_ext::HostExtensionHandles,
};
use rynthvx::{
    app::App,
    eframe,
    model::beats,
    plugin::{HostCommand, HostMode, PluginHostBridge, sync_time_axis_from_host},
    synthesis::runtime::Runtime,
};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};
use vst3::{
    ComPtr, ComRef,
    Steinberg::Vst::{
        IComponentHandler, IComponentHandler2, IComponentHandler2Trait, IComponentHandlerTrait,
        RestartFlags_,
    },
};

pub struct SharedAppContainer {
    pub app: Option<App>,
}

// `App` runs strictly on the DAW's GUI thread; Mutex guards cross-thread initialization/teardown.
unsafe impl Send for SharedAppContainer {}

struct HeadlessEngine {
    project: rynthvx::model::Project,
    runtime: Runtime,
}

unsafe impl Send for HeadlessEngine {}

pub struct PluginSession {
    pub host: Arc<PluginHostBridge>,
    pub host_ext: Mutex<HostExtensionHandles>,
    pub component_handler: Mutex<Option<ComPtr<IComponentHandler>>>,
    pub shared_app: Arc<Mutex<SharedAppContainer>>,
    pub view_attached: AtomicBool,
    had_native_tempo_map: AtomicBool,
    headless: Arc<Mutex<Option<HeadlessEngine>>>,
    bridge_client: Mutex<Option<AraBridgeClient>>,
    ara_reextract_hook: Mutex<Option<Arc<dyn Fn(&str) + Send + Sync>>>,
    command_pump_stop: Arc<std::sync::atomic::AtomicBool>,
    command_pump: Mutex<Option<thread::JoinHandle<()>>>,
}

impl PluginSession {
    pub fn new(mode: HostMode) -> Arc<Self> {
        #[cfg(windows)]
        crate::view::pin_dll_for_worker_pools();
        let host = PluginHostBridge::new(mode);
        let headless = Arc::new(Mutex::new(None));
        let shared_app = Arc::new(Mutex::new(SharedAppContainer { app: None }));
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));

        let session = Arc::new(Self {
            host: Arc::clone(&host),
            host_ext: Mutex::new(HostExtensionHandles::default()),
            component_handler: Mutex::new(None),
            shared_app,
            view_attached: AtomicBool::new(false),
            had_native_tempo_map: AtomicBool::new(false),
            headless,
            bridge_client: Mutex::new(None),
            ara_reextract_hook: Mutex::new(None),
            command_pump_stop: stop,
            command_pump: Mutex::new(None),
        });

        if mode == HostMode::Vst3Instrument {
            let client = AraBridgeClient::start(Arc::clone(&host));
            if let Ok(mut slot) = session.bridge_client.lock() {
                *slot = Some(client);
            }
        }

        let weak = Arc::downgrade(&session);
        if let Ok(handle) = thread::Builder::new()
            .name("rynthv-plugin-session".into())
            .spawn(move || {
                while let Some(sess) = weak.upgrade() {
                    if sess.command_pump_stop.load(Ordering::Acquire) {
                        break;
                    }
                    sess.tick_background();
                    thread::sleep(Duration::from_millis(20));
                }
            })
        && let Ok(mut slot) = session.command_pump.lock()
        {
            *slot = Some(handle);
        }

        session
    }

    pub fn set_component_handler(&self, handler: *mut IComponentHandler) {
        if let Ok(mut slot) = self.component_handler.lock() {
            *slot = unsafe { ComRef::from_raw(handler) }.map(|r| r.to_com_ptr());
        }
    }

    pub fn mark_component_dirty(&self) {
        let Ok(guard) = self.component_handler.lock() else {
            return;
        };
        let Some(handler) = guard.as_ref() else {
            return;
        };
        if let Some(h2) = handler.cast::<IComponentHandler2>() {
            unsafe {
                h2.setDirty(1);
            }
        }
    }

    pub fn request_restart(&self, flags: i32) {
        let Ok(guard) = self.component_handler.lock() else {
            return;
        };
        if let Some(handler) = guard.as_ref() {
            unsafe {
                handler.restartComponent(flags);
            }
        }
    }

    /// Loads state JSON into both the headless background synthesis engine and any open/deferred UI.
    pub fn apply_restored_state(&self, data: &[u8]) -> Result<(), String> {
        self.host.restore_state_json(data)?;
        let json = self
            .host
            .latest_project_json
            .read()
            .ok()
            .and_then(|j| j.clone());
        if let Some(json_str) = json
            && let Ok(loaded) = rynthvx::storage::decode_rvp_bytes(json_str.as_bytes())
        {
            self.load_headless_project(loaded.project);
        }
        Ok(())
    }

    pub fn load_headless_project(&self, project: rynthvx::model::Project) {
        if let Ok(mut slot) = self.headless.lock() {
            let mut runtime = Runtime::new(eframe::egui::Context::default());
            runtime.set_plugin_host(Arc::clone(&self.host));
            runtime.reset_project();
            runtime.sync_mixer(&project);
            runtime.sync_project(&project, 1);
            *slot = Some(HeadlessEngine { project, runtime });
        }
    }

    pub fn take_headless_project(&self) -> Option<rynthvx::model::Project> {
        self.headless
            .lock()
            .ok()
            .and_then(|mut slot| slot.take().map(|e| e.project))
    }

    pub fn current_project_snapshot(&self) -> Option<rynthvx::model::Project> {
        if let Ok(app_guard) = self.shared_app.try_lock()
            && let Some(app) = app_guard.app.as_ref()
        {
            return Some(app.editor.project.clone());
        }
        self.headless
            .lock()
            .ok()
            .and_then(|h| h.as_ref().map(|e| e.project.clone()))
    }

    pub fn set_ara_reextract_hook(&self, hook: Option<Arc<dyn Fn(&str) + Send + Sync>>) {
        if let Ok(mut slot) = self.ara_reextract_hook.lock() {
            *slot = hook;
        }
    }

    pub fn serialize_state(&self) -> Result<Vec<u8>, String> {
        let fallback = self
            .headless
            .lock()
            .ok()
            .and_then(|h| h.as_ref().map(|e| e.project.clone()));
        self.host.serialize_state_json(fallback.as_ref())
    }

    fn tick_background(&self) {
        let attached = self.view_attached.load(Ordering::Acquire);
        if !attached {
            self.dispatch_host_commands();
            if let Ok(mut app_guard) = self.shared_app.try_lock()
                && let Some(app) = app_guard.app.as_mut()
            {
                app.tick_plugin_background();
            } else if let Ok(mut guard) = self.headless.try_lock()
                && let Some(engine) = guard.as_mut()
            {
                if let Ok(t) = self.host.transport.try_read() {
                    if self.host.effective_sync_tempo_with_host() {
                        sync_time_axis_from_host(&mut engine.project, &t);
                    }
                    self.host.audio.set_time_axis(&engine.project.time);
                    engine.runtime.sync_mixer(&engine.project);
                    engine.runtime.sync_project(&engine.project, 1);
                    engine
                        .runtime
                        .sync_transport(t.playing, t.effective_seconds(&engine.project.time), false);
                }
                engine.runtime.poll();
            }
        }
    }

    /// Dispatches queued plugin host commands. Called directly on the Win32 GUI thread when the
    /// editor view is attached so host COM/REAPER/FL Studio APIs never run from background threads.
    pub fn dispatch_host_commands(&self) {
        let is_fl_linked = self
            .host
            .capabilities
            .read()
            .is_ok_and(|c| c.is_fl_studio())
            && self
                .host
                .saved_state
                .read()
                .is_ok_and(|s| s.session_configuration.fl_link_enabled);

        if let Ok(ext) = self.host_ext.lock() {
            let native_tempos = if is_fl_linked {
                ext.read_fl_tempo_map()
            } else if ext.capabilities.has_reaper_api
                && self.host.effective_sync_tempo_with_host()
            {
                ext.read_reaper_tempo_map()
            } else {
                Vec::new()
            };
            if !native_tempos.is_empty() {
                self.had_native_tempo_map.store(true, Ordering::Release);
                if let Ok(mut transport) = self.host.transport.write()
                    && transport.ara_tempo_map != native_tempos
                {
                    transport.ara_tempo_map = native_tempos;
                    let snapshot = transport.clone();
                    drop(transport);
                    self.host
                        .push_ui_event(rynthvx::plugin::UiBridgeEvent::HostTempoUpdated(snapshot));
                }
            } else if self.had_native_tempo_map.swap(false, Ordering::AcqRel)
                && let Ok(mut transport) = self.host.transport.write()
                && !transport.ara_tempo_map.is_empty()
            {
                transport.ara_tempo_map.clear();
                let snapshot = transport.clone();
                drop(transport);
                self.host
                    .push_ui_event(rynthvx::plugin::UiBridgeEvent::HostTempoUpdated(snapshot));
            }
        }

        let current_time = self.current_project_snapshot().map(|p| p.time);

        for cmd in self.host.drain_commands() {
            match cmd {
                HostCommand::MarkStateDirty => self.mark_component_dirty(),
                HostCommand::ChannelLayoutChanged(_) => {
                    self.mark_component_dirty();
                    self.request_restart(RestartFlags_::kIoChanged as i32);
                }
                HostCommand::RequestHostPlayback(playing) => {
                    let forwarded = self
                        .host_ext
                        .lock()
                        .is_ok_and(|ext| {
                            (!ext.capabilities.is_fl_studio() || is_fl_linked)
                                && ext.request_playback(playing)
                        });
                    if !forwarded
                        && let Ok(client) = self.bridge_client.lock()
                        && let Some(c) = client.as_ref()
                    {
                        c.request_playback(playing);
                    }
                }
                HostCommand::RequestHostPlayhead(sec) => {
                    let beats_pos = current_time
                        .as_ref()
                        .map(|t| beats(t.position_at(sec.max(0.0))));
                    let forwarded = self
                        .host_ext
                        .lock()
                        .is_ok_and(|ext| {
                            (!ext.capabilities.is_fl_studio() || is_fl_linked)
                                && ext.request_playhead(sec, beats_pos)
                        });
                    if !forwarded
                        && let Ok(client) = self.bridge_client.lock()
                        && let Some(c) = client.as_ref()
                    {
                        c.request_playhead(sec);
                    }
                }
                HostCommand::RequestHostLoop(en) => {
                    let forwarded = self
                        .host_ext
                        .lock()
                        .is_ok_and(|ext| {
                            (!ext.capabilities.is_fl_studio() || is_fl_linked)
                                && ext.request_loop(en)
                        });
                    if !forwarded
                        && let Ok(client) = self.bridge_client.lock()
                        && let Some(c) = client.as_ref()
                    {
                        c.request_loop_enabled(en);
                    }
                }
                HostCommand::RequestHostLoopRange(start, duration) => {
                    let forwarded = current_time.as_ref().is_some_and(|t| {
                        let start_q = beats(t.position_at(start.max(0.0)));
                        let end_q = beats(t.position_at((start + duration.max(0.0)).max(0.0)));
                        self.host_ext
                            .lock()
                            .is_ok_and(|ext| is_fl_linked && ext.request_loop_range(start_q, end_q))
                    });
                    if !forwarded
                        && let Ok(client) = self.bridge_client.lock()
                        && let Some(c) = client.as_ref()
                    {
                        c.request_loop_range(start, duration);
                    }
                }
                HostCommand::SaveModeChanged { .. } => self.mark_component_dirty(),
                HostCommand::ToggleAraBridge(_)
                | HostCommand::ToggleFlLink(_)
                | HostCommand::ToggleSyncTempo(_)
                | HostCommand::ResizeWindow(_, _) => {}
                HostCommand::RequestAraNoteReextract(id) => {
                    if let Ok(guard) = self.ara_reextract_hook.lock()
                        && let Some(hook) = guard.as_ref()
                    {
                        hook(&id);
                    }
                }
            }
        }
    }
}

impl Drop for PluginSession {
    fn drop(&mut self) {
        self.command_pump_stop.store(true, Ordering::Release);
        if let Ok(mut slot) = self.command_pump.lock()
            && let Some(h) = slot.take()
        {
            let _ = h.join();
        }
        if let Ok(mut bc) = self.bridge_client.lock() {
            bc.take();
        }
        if let Ok(mut app) = self.shared_app.lock() {
            app.app.take();
        }
        if let Ok(mut hl) = self.headless.lock() {
            hl.take();
        }
    }
}
