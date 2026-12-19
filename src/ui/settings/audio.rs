//! Settings > Audio & MIDI: output device, format, buffer, monitor gain and MIDI input.

use super::widgets::*;
use crate::{
    app::App,
    synthesis::audio::output::{self, Capabilities, DeviceEntry, OutputSettings},
};
use eframe::egui::*;
use std::sync::Arc;

const ERROR: Color32 = Color32::from_rgb(218, 142, 126);

/// Device lists, scanned when the page opens and when the audio system or device changes.
struct Devices {
    scanned_for: (String, String),
    hosts: Vec<&'static str>,
    outputs: Result<Vec<DeviceEntry>, String>,
    capabilities: Result<Capabilities, String>,
}
#[derive(Clone, Default)]
struct PageState {
    devices: Option<Arc<Devices>>,
    last_frame: u64,
}

/// Device lists for the page or panel with `id`, rescanned when it reopens or the device changes.
fn scanned(ui: &Ui, id: Id, settings: &OutputSettings) -> Arc<Devices> {
    let mut state: PageState = ui.ctx().data_mut(|d| d.get_temp(id)).unwrap_or_default();
    let frame = ui.ctx().cumulative_frame_nr();
    let key = (settings.host.clone(), settings.device.clone());
    let reopened = state.last_frame + 1 < frame;
    if reopened || state.devices.as_ref().is_none_or(|d| d.scanned_for != key) {
        state.devices = Some(Arc::new(scan(settings, reopened || state.devices.is_none(), state.devices.as_deref())));
    }
    state.last_frame = frame;
    let devices = state.devices.clone().expect("scanned devices");
    ui.ctx().data_mut(|d| d.insert_temp(id, state));
    devices
}

/// The output device and MIDI input rows, as first-run setup shows them.
pub(crate) fn device_rows(app: &mut App, ui: &mut Ui) {
    if !app.host.is_plugin() {
        let devices = scanned(ui, Id::new("setup-audio-devices"), &app.preferences.audio);
        let before = app.preferences.audio.device.clone();
        device_row(ui, &mut app.preferences.audio, &devices);
        if app.preferences.audio.device != before {
            app.preferences.audio.sample_rate = 0;
            app.synthesis.configure_output(&app.preferences.audio);
        }
    }
    midi_input(app, ui);
}

pub(super) fn show(app: &mut App, ui: &mut Ui) {
    let devices = scanned(ui, Id::new("settings-audio-page"), &app.preferences.audio);

    let before = app.preferences.audio.clone();
    if app.host.is_plugin() {
        let mut gain_db = before.gain_db;
        row(ui, crate::i18n::t("Master Monitor Gain"), |ui| {
            crate::ui::slider::value(
                ui,
                "master-monitor-gain",
                &mut gain_db,
                f64::from(OutputSettings::MIN_GAIN_DB),
                f64::from(OutputSettings::MAX_GAIN_DB),
                0.0,
                0.5,
                " dB",
            );
        });
        if gain_db != before.gain_db {
            app.preferences.audio.gain_db = gain_db;
            app.host.audio.set_master_gain(app.preferences.audio.linear_gain());
        }

        section(ui, crate::i18n::t("Host Audio Routing"));
        let caps = app
            .host
            .capabilities
            .read()
            .map(|c| c.clone())
            .unwrap_or_default();
        let transport = app
            .host
            .transport
            .read()
            .map(|t| t.clone())
            .unwrap_or_default();
        row(ui, crate::i18n::t("DAW Host"), |ui| {
            let host_text = if caps.host_name.is_empty() {
                "VST3 Host".to_owned()
            } else {
                caps.host_name.clone()
            };
            ui.label(format!("{host_text} ({:.0} Hz)", transport.sample_rate));
        });
        let current_layout = app.host.channel_layout();
        let mut chosen_layout = current_layout;
        row(ui, crate::i18n::t("Channel Layout"), |ui| {
            crate::ui::theme::dropdown("plugin-channel-layout")
                .width(ui.available_width())
                .selected_text(chosen_layout.label())
                .show_ui(ui, |ui| {
                    for layout in crate::plugin::PluginChannelLayout::ALL {
                        ui.selectable_value(&mut chosen_layout, layout, layout.label())
                            .on_hover_text(layout.description());
                    }
                });
        });
        if chosen_layout != current_layout {
            app.host.set_channel_layout(chosen_layout);
        }
        let sync_forced = app.host.is_tempo_sync_forced_by_link();
        let mut sync_tempo = app.host.effective_sync_tempo_with_host();
        if ui
            .add_enabled(
                !sync_forced,
                Checkbox::new(
                    &mut sync_tempo,
                    crate::i18n::t("Synchronize Tempo with Host"),
                ),
            )
            .on_disabled_hover_text(crate::i18n::t(
                "Tempo synchronization is always enabled while FL Studio Link or ARA2 is active",
            ))
            .changed()
        {
            app.toggle_sync_tempo_with_host();
        }
        let is_fl_studio = app
            .host
            .capabilities
            .read()
            .is_ok_and(|c| c.is_fl_studio());
        if !app.host.is_ara() && is_fl_studio {
            let mut fl_enabled = app
                .host
                .saved_state
                .read()
                .is_ok_and(|s| s.session_configuration.fl_link_enabled);
            if ui
                .checkbox(&mut fl_enabled, crate::i18n::t("FL Studio Link"))
                .changed()
            {
                app.set_fl_link_enabled(fl_enabled);
            }
        } else if !app.host.is_ara() {
            let mut ara_enabled = app
                .host
                .saved_state
                .read()
                .is_ok_and(|s| s.session_configuration.ara_bridge_enabled);
            if ui
                .checkbox(&mut ara_enabled, crate::i18n::t("Enable ARA Bridge Link"))
                .changed()
            {
                if let Ok(mut saved) = app.host.saved_state.write() {
                    saved.session_configuration.ara_bridge_enabled = ara_enabled;
                }
                app.host
                    .push_command(crate::plugin::HostCommand::ToggleAraBridge(ara_enabled));
                app.host
                    .push_command(crate::plugin::HostCommand::MarkStateDirty);
            }
        }
    } else {
        let audio = &mut app.preferences.audio;
        row(ui, crate::i18n::t("Master Monitor Gain"), |ui| {
            crate::ui::slider::value(
                ui,
                "master-monitor-gain",
                &mut audio.gain_db,
                f64::from(OutputSettings::MIN_GAIN_DB),
                f64::from(OutputSettings::MAX_GAIN_DB),
                0.0,
                0.5,
                " dB",
            );
        });
        section(ui, crate::i18n::t("Audio Output"));
        host_row(ui, audio, &devices);
        device_row(ui, audio, &devices);
        rate_row(ui, audio, &devices);
        buffer_row(ui, audio, &devices);
        if audio.host != before.host {
            audio.device.clear();
            audio.sample_rate = 0;
            audio.buffer_frames = 0;
        } else if audio.device != before.device {
            audio.sample_rate = 0;
        }
        if let Err(error) = &devices.capabilities {
            ui.colored_label(ERROR, crate::i18n::message(error));
        }
        if let Some(error) = app.synthesis.playback_error() {
            ui.colored_label(ERROR, crate::i18n::message(&error));
        }
        if app.preferences.audio != before {
            app.synthesis.configure_output(&app.preferences.audio);
        }
    }

    section(ui, crate::i18n::t("MIDI Input"));
    midi_input(app, ui);
}

#[derive(Clone, Default)]
struct MidiDevices {
    ports: Option<Result<Vec<String>, String>>,
    error: Option<String>,
    last_frame: u64,
}

fn midi_input(app: &mut App, ui: &mut Ui) {
    let id = Id::new("midi-input-devices");
    let mut devices: MidiDevices = ui
        .ctx()
        .data_mut(|data| data.get_temp(id))
        .unwrap_or_default();
    let frame = ui.ctx().cumulative_frame_nr();
    if devices.ports.is_none() || frame > devices.last_frame + 1 {
        devices.ports = Some(app.synthesis.available_midi_inputs());
    }
    devices.last_frame = frame;
    let is_plugin = app.host.is_plugin();
    let before = app.preferences.active_midi_input(is_plugin).to_owned();
    let mut chosen = before.clone();
    row(ui, crate::i18n::t("MIDI Input Device"), |ui| {
        let ports = devices.ports.as_ref().and_then(|ports| ports.as_ref().ok());
        let selected = if before.is_empty() {
            crate::i18n::t("Off").to_owned()
        } else if ports.is_some_and(|ports| ports.contains(&before)) {
            before.clone()
        } else {
            format!("{before} (not connected)")
        };
        crate::ui::theme::dropdown("settings-midi-input")
            .width(ui.available_width()).truncate()
            .selected_text(selected)
            .show_ui(ui, |ui| {
                ui.selectable_value(
                    &mut chosen,
                    String::new(),
                    crate::i18n::t("Off"),
                );
                if let Some(ports) = ports {
                    for port in ports {
                        ui.selectable_value(&mut chosen, port.clone(), port);
                    }
                }
            });
    });
    if ui.button(crate::i18n::t("Refresh MIDI Devices")).clicked() {
        devices.ports = Some(app.synthesis.available_midi_inputs());
    }
    if chosen != before {
        app.stop_midi_recording(false);
        app.preferences.set_active_midi_input(is_plugin, chosen);
        let active = app.preferences.active_midi_input(is_plugin).to_owned();
        devices.error = app.synthesis.set_midi_input(&active).err();
    }
    if let Some(Err(error)) = &devices.ports {
        ui.colored_label(crate::ui::theme::MUTED(), error);
    }
    if let Some(error) = &devices.error {
        ui.colored_label(crate::ui::theme::MUTED(), error);
    }
    ui.ctx().data_mut(|data| data.insert_temp(id, devices));
}

fn scan(settings: &OutputSettings, full: bool, previous: Option<&Devices>) -> Devices {
    let hosts = previous.filter(|_| !full).map_or_else(output::hosts, |previous| previous.hosts.clone());
    let outputs = match previous.filter(|p| !full && p.scanned_for.0 == settings.host) {
        Some(previous) => previous.outputs.clone(),
        None => output::output_devices(&settings.host).map_err(|e| e.to_string()),
    };
    Devices {
        scanned_for: (settings.host.clone(), settings.device.clone()),
        hosts,
        outputs,
        capabilities: output::capabilities(settings).map_err(|e| e.to_string()),
    }
}

fn host_row(ui: &mut Ui, audio: &mut OutputSettings, devices: &Devices) {
    row(ui, crate::i18n::t("Audio System"), |ui| {
        let current = if audio.host.is_empty() {
            devices.hosts.first().copied().unwrap_or("")
        } else {
            audio.host.as_str()
        };
        let current = current.to_owned();
        crate::ui::theme::dropdown("settings-audio-system")
            .width(ui.available_width()).truncate()
            .selected_text(&current)
            .show_ui(ui, |ui| {
                for (index, host) in devices.hosts.iter().enumerate() {
                    // The default system is stored as empty so it follows the platform default.
                    let value = if index == 0 { String::new() } else { (*host).to_owned() };
                    ui.selectable_value(&mut audio.host, value, *host);
                }
            });
    });
}

fn device_row(ui: &mut Ui, audio: &mut OutputSettings, devices: &Devices) {
    let outputs = devices.outputs.as_deref().unwrap_or_default();
    let width = option_width(ui, std::iter::once(crate::i18n::t("System Default Output Device"))
        .chain(outputs.iter().map(|device| device.name.as_str())));
    row_sized(ui, crate::i18n::t("Output Device"), None, width.max(200.0), |ui| {
        let outputs = devices.outputs.as_deref().unwrap_or_default();
        let selected = if audio.device.is_empty() {
            crate::i18n::t("System Default Output Device").to_owned()
        } else {
            outputs
                .iter()
                .find(|d| d.id == audio.device)
                .map(|d| d.name.clone())
                .unwrap_or_else(|| crate::i18n::t("Not Connected (Using System Default)").to_owned())
        };
        crate::ui::theme::dropdown("settings-output-device")
            .width(ui.available_width()).truncate()
            .selected_text(selected)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut audio.device, String::new(), crate::i18n::t("System Default Output Device"));
                for device in outputs {
                    ui.selectable_value(&mut audio.device, device.id.clone(), &device.name);
                }
            }).response.into()
    });
}

fn rate_row(ui: &mut Ui, audio: &mut OutputSettings, devices: &Devices) {
    row(ui, crate::i18n::t("Sample Rate"), |ui| {
        let caps = devices.capabilities.as_ref().ok();
        let default = caps.map_or(crate::i18n::t("Device Default").to_owned(), |c| {
            crate::lformat!("Device Default ({} Hz)", c.default_rate)
        });
        let selected = if audio.sample_rate == 0 { default.clone() } else { format!("{} Hz", audio.sample_rate) };
        crate::ui::theme::dropdown("settings-sample-rate")
            .width(ui.available_width()).truncate()
            .selected_text(selected)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut audio.sample_rate, 0, default);
                for rate in caps.map(|c| c.rates.as_slice()).unwrap_or_default() {
                    ui.selectable_value(&mut audio.sample_rate, *rate, format!("{rate} Hz"));
                }
            });
    });
}

fn buffer_row(ui: &mut Ui, audio: &mut OutputSettings, devices: &Devices) {
    row(ui, crate::i18n::t("Buffer Size (Samples)"), |ui| {
        let (min, max) = devices
            .capabilities
            .as_ref()
            .ok()
            .and_then(|c| c.buffer)
            .filter(|&(lo, hi)| lo < hi)
            .map_or((64, 4096), |(lo, hi)| (lo.max(16), hi.max(lo.max(16))));
        let auto = output::AUTO_BUFFER.clamp(min, max);
        let is_auto = audio.buffer_frames == 0;
        let current = if is_auto {
            auto
        } else {
            audio.buffer_frames.clamp(min, max)
        };
        let format = |v: f64| {
            let frames = v.round() as u32;
            if is_auto && frames == auto {
                crate::lformat!("Auto {auto}")
            } else {
                format!("{frames}")
            }
        };
        let id = ui.make_persistent_id("settings-buffer-size");
        let slider = crate::ui::slider::Slider::new(
            id,
            "",
            f64::from(current),
            f64::from(min),
            f64::from(max),
            f64::from(auto),
        )
        .step(16.0)
        .numeric(true)
        .format(&format)
        .show(ui);
        if let Some(change) = slider.change {
            audio.buffer_frames = if change.reset {
                0
            } else {
                (change.value.round() as u32).clamp(min, max)
            };
        }
        slider
            .response
            .on_hover_text(crate::i18n::t("Double-click to reset to Automatic"));
    });
}
