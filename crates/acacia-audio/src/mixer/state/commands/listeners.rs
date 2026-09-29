use super::*;

impl MixerEngine {
    pub(super) fn apply_listener_command(&mut self, command: AudioCommand) {
        match command {
            AudioCommand::SetListener { index, listener } => {
                if self.listeners.set(index, listener).is_ok()
                    && listener.is_none_or(|listener| !listener.enabled || listener.weight == 0.0)
                {
                    for spatial in &mut self.spatial_voices {
                        spatial.listeners[index].reset();
                    }
                    for voice in self.active_voices.slots_mut().iter_mut().flatten() {
                        if let Some(custom) = &mut voice.spatializer {
                            custom.renderer_mut(index).reset();
                        }
                    }
                }
            }
            AudioCommand::SetVoiceListeners {
                voice_id,
                selection,
            } => {
                if let Some(voice) = self.voice_mut(&voice_id) {
                    voice.listeners = selection;
                }
            }
            AudioCommand::SetVoiceListenerOcclusion {
                voice_id,
                listener,
                occlusion,
            } => {
                if let Some(voice) = self.voice_mut(&voice_id) {
                    voice.listener_occlusion[listener] = occlusion;
                }
            }
            _ => unreachable!("listener command dispatch"),
        }
    }
}
