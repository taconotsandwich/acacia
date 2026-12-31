//! The script calls of one accepted automation curve, `AudioAutomation`.

use acacia_audio_clock::clock::automation::control::AudioAutomationTargetInternal;
use acacia_audio_clock::{AudioAutomation, AudioAutomationPoint, AudioAutomationTarget};
use acacia_audio_core::AudioError;
use acacia_audio_mixer_control::control::internal::AudioMixerInternal;
use acacia_script_host::ctx::ScriptCtx;

use super::sealed::Sealed;
use crate::Audio;
use crate::engine::access::{read_audio, read_mixer, write_audio, write_mixer};

/// Writes through whichever resource plays the curve.
macro_rules! write_owner {
    ($target:expr, $ctx:expr, |$owner:ident| $write:expr) => {
        if $target.is_bus() {
            write_mixer($ctx, |$owner| $write)
        } else {
            write_audio($ctx, |$owner| $write)
        }
    };
}

impl Audio {
    /// Play a curve on `target` from the DSP clock. A new curve replaces the
    /// one the target has.
    pub fn schedule_automation(
        ctx: &mut ScriptCtx<'_>,
        target: AudioAutomationTarget,
        points: &[AudioAutomationPoint],
    ) -> Result<AudioAutomation, AudioError> {
        write_owner!(target, ctx, |owner| owner.schedule_automation(target, points))
    }
}

impl Sealed for AudioAutomation {}

/// The script calls of an accepted [`AudioAutomation`], the Rust twins of the
/// members of C# `AudioAutomation`. Edits keep the handle; cancelling, or a new
/// curve on the same target, invalidates it.
///
/// Declared-access scripts declare the handle the curve's target belongs to:
/// `call_read(AudioBus)` or `call_read(AudioVoice)` for
/// [`points`](Self::points), `call_write` of the same for the rest.
pub trait AudioAutomationScriptExt: Sealed {
    /// The points of the curve, in DSP order.
    fn points(&self, ctx: &ScriptCtx<'_>) -> Result<Vec<AudioAutomationPoint>, AudioError>;

    /// Replace every point of the curve.
    fn replace_points(&self, ctx: &mut ScriptCtx<'_>, points: &[AudioAutomationPoint]) -> Result<(), AudioError>;

    /// Add one point, replacing one at the same DSP sample.
    fn add_point(&self, ctx: &mut ScriptCtx<'_>, point: AudioAutomationPoint) -> Result<(), AudioError>;

    /// Remove the points from DSP sample `first` through `last`.
    fn remove_points(&self, ctx: &mut ScriptCtx<'_>, first: u64, last: u64) -> Result<(), AudioError>;

    /// Remove the curve and expose the current base control, including fades
    /// and snapshots.
    fn cancel(&self, ctx: &mut ScriptCtx<'_>) -> Result<(), AudioError>;
}

impl AudioAutomationScriptExt for AudioAutomation {
    fn points(&self, ctx: &ScriptCtx<'_>) -> Result<Vec<AudioAutomationPoint>, AudioError> {
        if self.target().is_bus() {
            read_mixer(ctx, |mixer| Ok(mixer.automation_points(*self)?.to_vec()))
        } else {
            read_audio(ctx, |state| Ok(state.automation_points(*self)?.to_vec()))
        }
    }

    fn replace_points(&self, ctx: &mut ScriptCtx<'_>, points: &[AudioAutomationPoint]) -> Result<(), AudioError> {
        write_owner!(self.target(), ctx, |owner| owner.replace_automation(*self, points))
    }

    fn add_point(&self, ctx: &mut ScriptCtx<'_>, point: AudioAutomationPoint) -> Result<(), AudioError> {
        write_owner!(self.target(), ctx, |owner| owner.add_automation_point(*self, point))
    }

    fn remove_points(&self, ctx: &mut ScriptCtx<'_>, first: u64, last: u64) -> Result<(), AudioError> {
        if last < first {
            return Err(AudioError::InvalidParameter {
                name: "automation points",
                reason: "automation range must be ordered",
            });
        }
        write_owner!(self.target(), ctx, |owner| owner
            .remove_automation_points(*self, first..=last))
    }

    fn cancel(&self, ctx: &mut ScriptCtx<'_>) -> Result<(), AudioError> {
        write_owner!(self.target(), ctx, |owner| owner.cancel_automation(*self))
    }
}
