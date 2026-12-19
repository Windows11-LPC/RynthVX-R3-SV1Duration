use super::{Runtime, playback::midi};
use crate::synthesis::audio::output::OutputSettings;

impl Runtime {
    /// Applies the output device settings, reopening the stream and reloading the
    /// project when the device, sample rate or buffer size changed.
    pub fn configure_output(&mut self, settings: &OutputSettings) {
        if self.output.as_ref() == Some(settings) {
            return;
        }
        let reopens = self.output.as_ref().is_none_or(|current| current.reopens(settings));
        self.output = Some(settings.clone());
        self.playback.configure(settings.clone(), reopens);
        if reopens {
            self.refresh_playback();
        }
    }

    /// Connects the named MIDI keyboard, or disconnects when `name` is empty.
    pub fn set_midi_input(&mut self, name: &str) -> Result<(), String> {
        self.playback.set_midi_input(name)
    }

    pub fn midi_inputs() -> Result<Vec<String>, String> {
        midi::ports()
    }

    pub fn available_midi_inputs(&self) -> Result<Vec<String>, String> {
        let mut ports = midi::ports()?;
        if self.plugin_host.is_some()
            && !ports.iter().any(|p| p == crate::plugin::VIRTUAL_MIDI_PORT)
        {
            ports.insert(0, crate::plugin::VIRTUAL_MIDI_PORT.to_owned());
        }
        Ok(ports)
    }

    pub fn start_midi_recording(&mut self) -> Result<(), String> {
        self.playback.start_midi_recording()
    }

    pub fn stop_midi_recording(&self) {
        self.playback.stop_midi_recording();
    }

    pub fn take_midi_events(&mut self) -> Vec<crate::midi::recording::Event> {
        self.playback.take_midi_events()
    }
}
