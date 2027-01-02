//! The script handle of one VCA, `AudioVca`.

use acacia_audio_clock::AudioFade;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_core::{AudioError, AudioVcaId};
use acacia_audio_mixer_control::control::internal::AudioMixerInternal;
use acacia_script_host::access::{CallAccess, layout_claim};
use acacia_script_host::ctx::ScriptCtx;
use acacia_script_host::registry::records::{CLAIM_AXIS_RESOURCE_READ, CLAIM_AXIS_RESOURCE_WRITE, LayoutClaim};

use crate::AudioMixer;
use crate::engine::access::{read_mixer, write_mixer};

/// A handle to one VCA, a volume control shared by the buses assigned to it.
/// The Rust twin of C# `AudioVca`.
///
/// Declared-access scripts declare `call_read(AudioVca)` for the calls that
/// take `&ScriptCtx` and `call_write(AudioVca)` for the rest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AudioVca {
    id: AudioVcaId,
}

impl AudioVca {
    /// The handle of VCA `id`.
    pub(crate) const fn of(id: AudioVcaId) -> Self {
        Self { id }
    }

    /// The runtime identifier of the VCA.
    pub const fn id(&self) -> AudioVcaId {
        self.id
    }
}

impl CallAccess for AudioVca {
    const READ: &'static [LayoutClaim] = &[layout_claim::<AudioMixer>("AudioMixer", CLAIM_AXIS_RESOURCE_READ)];
    const WRITE: &'static [LayoutClaim] = &[layout_claim::<AudioMixer>("AudioMixer", CLAIM_AXIS_RESOURCE_WRITE)];
}

fn unknown(id: AudioVcaId) -> AudioError {
    AudioError::InvalidBus(format!("VCA {}", id.raw()))
}

impl AudioVca {
    /// The authored name of the VCA.
    pub fn name(&self, ctx: &ScriptCtx<'_>) -> Result<String, AudioError> {
        read_mixer(ctx, |mixer| {
            mixer
                .vca(self.id)
                .map(|vca| vca.name.clone())
                .ok_or_else(|| unknown(self.id))
        })
    }

    /// Linear volume, where 1.0 is unity gain.
    pub fn volume(&self, ctx: &ScriptCtx<'_>) -> Result<f32, AudioError> {
        read_mixer(ctx, |mixer| mixer.vca_volume(self.id).ok_or_else(|| unknown(self.id)))
    }

    /// Set the linear volume at once (finite and non-negative).
    pub fn set_volume(&self, ctx: &mut ScriptCtx<'_>, volume: f32) -> Result<(), AudioError> {
        self.fade_volume_to(ctx, volume, AudioFade::IMMEDIATE)
    }

    /// Set the linear volume, reached over `fade`.
    pub fn fade_volume_to(&self, ctx: &mut ScriptCtx<'_>, volume: f32, fade: AudioFade) -> Result<(), AudioError> {
        write_mixer(ctx, |mixer| mixer.set_vca_volume(self.id, volume, fade))
    }
}
