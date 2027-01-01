use super::AudioState;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_core::{AudioError, AudioVoiceId};
use acacia_audio_mixer::command::AudioCommand;
use acacia_audio_mixer::mixer::topology::config::GraphLayoutInternal;
use acacia_audio_spatial::PreparedAudioReverbZones;
use acacia_audio_voice::voice::source::AudioPlaybackState;

/// Control-side state of the active and pending compiled reverb send snapshots.
#[derive(Default)]
pub struct AudioReverbSendState {
    published: PreparedAudioReverbZones,
    pending: Option<(u64, PreparedAudioReverbZones)>,
    committed_revision: Option<u64>,
}

impl AudioReverbSendState {
    pub(crate) fn clear(&mut self) {
        self.published = PreparedAudioReverbZones::default();
        self.pending = None;
        self.committed_revision = None;
    }
}

impl AudioState {
    pub fn reverb_sends(&self) -> &PreparedAudioReverbZones {
        &self.reverb_sends.published
    }

    pub fn committed_reverb_revision(&self) -> Option<u64> {
        self.reverb_sends.committed_revision
    }

    pub fn pending_reverb_revision(&self) -> Option<u64> {
        self.reverb_sends.pending.as_ref().map(|(revision, _)| *revision)
    }

    /// Validate and atomically submit `prepared` to the audio command queue.
    /// Failed queue submission preserves `committed_reverb_revision` and stores
    /// the desired snapshot for retry on a later update.
    pub fn publish_reverb_sends(
        &mut self,
        prepared: PreparedAudioReverbZones,
        revision: u64,
    ) -> Result<(), AudioError> {
        if self.reverb_sends.pending.is_none()
            && self.reverb_sends.committed_revision == Some(revision)
            && self.reverb_sends.published.recorded() == prepared.recorded()
        {
            return Ok(());
        }
        if self.reverb_sends.pending.is_none() && self.reverb_sends.published.recorded() == prepared.recorded() {
            self.reverb_sends.committed_revision = Some(revision);
            return Ok(());
        }
        prepared.recorded().validate()?;
        acacia_audio_mixer::mixer::topology::GraphLayout::with_config(&self.runtime_config, |layout| {
            for bus in prepared.recorded().buses.iter().flatten() {
                if layout.index(*bus).is_none() {
                    return Err(AudioError::InvalidBus(format!("unknown audio bus id {}", bus.raw())));
                }
            }
            Ok(())
        })?;
        match self.send_control(AudioCommand::SetReverbSends(Box::new(prepared.clone()))) {
            Ok(()) => {
                self.reverb_sends.published = prepared;
                self.reverb_sends.committed_revision = Some(revision);
                self.reverb_sends.pending = None;
                Ok(())
            }
            Err(error) => {
                self.reverb_sends.pending = Some((revision, prepared));
                Err(error)
            }
        }
    }

    /// Retry a previously rejected reverb snapshot submission if one is queued.
    pub fn retry_pending_reverb_sends(&mut self) -> Result<(), AudioError> {
        let Some((revision, prepared)) = self.reverb_sends.pending.clone() else {
            return Ok(());
        };
        self.publish_reverb_sends(prepared, revision)
    }

    pub fn voice_reverb_level(&self, voice: AudioVoiceId) -> Result<f32, AudioError> {
        if self.voice_state(voice) == AudioPlaybackState::Invalid {
            return Err(AudioError::NoVoiceSlot);
        }
        Ok(self.tracked(voice)?.reverb_level)
    }

    pub fn set_reverb_level(&mut self, voice: AudioVoiceId, level: f32) -> Result<(), AudioError> {
        self.voice_reverb_level(voice)?;
        if !level.is_finite() || level < 0.0 {
            return Err(AudioError::InvalidParameter {
                name: "reverb_level",
                reason: "voice reverb level must be finite and nonnegative",
            });
        }
        self.send_control(AudioCommand::SetVoiceReverbLevel { voice_id: voice, level })?;
        self.tracked_voices
            .get_mut(&voice)
            .expect("validated voice")
            .reverb_level = level;
        Ok(())
    }
}
