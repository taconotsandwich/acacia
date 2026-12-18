use super::super::*;
use crate::command::ReflectCommand;

use crate::mixer::reclaim::Reclaim;

use crate::mixer::state::ReflectionStorage;

use acacia_audio_spatial::spatial::paths::VoiceTap;

impl MixerEngine {
    pub(in super::super) fn apply_reflect_lane(&mut self, command: ReflectCommand) {
        match command {
            ReflectCommand::Prepare { storage } => self.prepare_reflections(storage),
            ReflectCommand::SetVoiceTaps { voice_id, taps } => {
                self.set_voice_taps(voice_id, taps);
            }
        }
    }

    /// Storage that cannot hold this mixer's blocks, or what the old storage
    /// holds, stays out. Every buffer it holds was sized off this thread.
    fn prepare_reflections(&mut self, mut storage: Box<ReflectionStorage>) {
        let fits = storage.fits(self.spatial_voices.len(), self.render_limits.max_frames)
            && self
                .reflections
                .as_deref()
                .is_none_or(|current| storage.covers(current));
        if !fits {
            self.retire_reflection_storage(storage);
            return;
        }
        if let Some(mut old) = self.reflections.take() {
            storage.take_over(&mut old);
            self.retire_reflection_storage(old);
        }
        self.reflections = Some(storage);
    }

    fn retire_reflection_storage(&mut self, storage: Box<ReflectionStorage>) {
        self.reclaimer
            .defer(Reclaim::Command(AudioCommand::Reflect(ReflectCommand::Prepare {
                storage,
            })));
    }

    fn retire_voice_taps(&mut self, voice_id: AudioVoiceId, taps: Box<[VoiceTap]>) {
        self.reclaimer
            .defer(Reclaim::Command(AudioCommand::Reflect(ReflectCommand::SetVoiceTaps {
                voice_id,
                taps,
            })));
    }

    /// Retires at most what this command brought and one older table, which is
    /// what admitting a command allows for.
    fn set_voice_taps(&mut self, voice_id: AudioVoiceId, taps: Box<[VoiceTap]>) {
        let Some(mut reflections) = self.reflections.take() else {
            self.retire_voice_taps(voice_id, taps);
            return;
        };
        let live = self.voice_mut(&voice_id).is_some();
        let spare = if taps.is_empty() || !live || !reflections.is_full() {
            None
        } else {
            reflections
                .voices()
                .find(|voice| self.voice_mut(voice).is_none())
                .copied()
        };
        let (retired, refused) = reflections.set_voice_taps(voice_id, taps, live, spare);
        self.reflections = Some(reflections);
        if let Some((voice, taps)) = retired {
            self.retire_voice_taps(voice, taps);
        }
        if let Some(taps) = refused {
            self.retire_voice_taps(voice_id, taps);
        }
    }
}
