use super::{Configuration, VoiceProcessor};

impl VoiceProcessor {
    pub(crate) fn can_update(&self, configuration: &Configuration) -> bool {
        self.room.is_some() == configuration.room.is_some()
            && self.primary.can_update(configuration)
    }

    pub(crate) fn set_parameters(&mut self, configuration: &Configuration) {
        if let (Some((room, air)), Some(parameters)) = (&mut self.room, configuration.room) {
            room.set_parameters(parameters);
            air.set_parameters(parameters);
        }
        self.primary.set_parameters(configuration);
        let mut aspiration = configuration.clone();
        aspiration.reverb = None;
        self.aspiration.set_parameters(&aspiration);
        self.threshold = configuration
            .compressor
            .map(|parameters| parameters.threshold);
    }

    pub(crate) fn update_stages(&mut self, configuration: &Configuration, prepared: &mut Self) {
        if self.room.is_some() != configuration.room.is_some() {
            std::mem::swap(&mut self.room, &mut prepared.room);
        }
        self.primary
            .update_stages(configuration, &mut prepared.primary);
        let mut aspiration = configuration.clone();
        aspiration.reverb = None;
        self.aspiration
            .update_stages(&aspiration, &mut prepared.aspiration);
    }

    pub(crate) fn reset(&mut self) {
        if let Some((room, air)) = &mut self.room {
            room.reset();
            air.reset();
        }
        self.primary.reset();
        self.aspiration.reset();
    }
}
