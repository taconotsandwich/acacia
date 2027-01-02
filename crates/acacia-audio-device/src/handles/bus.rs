//! The script handle of one mixer bus, `AudioBus`.

use acacia_audio_clock::{AudioEffect, AudioFade, AudioSendTap};
use acacia_audio_core::engine::RawId as _;
use acacia_audio_core::units::db_to_linear_clamped;
use acacia_audio_core::{AudioBusId, AudioError};
use acacia_audio_mixer::mixer::graph::meter::BusMeterSnapshot;
use acacia_audio_mixer::schema::hdr::AudioHdrConfig;
use acacia_audio_mixer_control::control::BusInfo;
use acacia_audio_mixer_control::control::internal::AudioMixerInternal;
use acacia_audio_voice::voice::modulation::AudioModulation;
use acacia_script_host::access::{CallAccess, layout_claim};
use acacia_script_host::ctx::ScriptCtx;
use acacia_script_host::registry::records::{CLAIM_AXIS_RESOURCE_READ, CLAIM_AXIS_RESOURCE_WRITE, LayoutClaim};

use crate::engine::access::{read_mixer, write_audio, write_mixer};
use crate::handles::AudioVca;
use crate::handles::effect::stale;
use crate::{Audio, AudioMixer};

/// A handle to one mixer bus, the Rust twin of C# `AudioBus`.
///
/// The lookups of [`AudioMixer`](crate::AudioMixer) return it. The handle is
/// plain data and every copy names the same bus. A handle of a bus the mixer
/// does not have answers [`AudioError::InvalidBus`].
///
/// Declared-access scripts declare `call_read(AudioBus)` for the calls that
/// take `&ScriptCtx` and `call_write(AudioBus)` for the rest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AudioBus {
    id: AudioBusId,
}

impl AudioBus {
    /// The handle of bus `id`.
    pub(crate) const fn of(id: AudioBusId) -> Self {
        Self { id }
    }

    /// The stable generated identifier of the bus.
    pub const fn id(&self) -> AudioBusId {
        self.id
    }
}

impl CallAccess for AudioBus {
    const READ: &'static [LayoutClaim] = &[layout_claim::<AudioMixer>("AudioMixer", CLAIM_AXIS_RESOURCE_READ)];
    const WRITE: &'static [LayoutClaim] = &[
        layout_claim::<AudioMixer>("AudioMixer", CLAIM_AXIS_RESOURCE_WRITE),
        layout_claim::<Audio>("Audio", CLAIM_AXIS_RESOURCE_WRITE),
    ];
}

fn unknown(id: AudioBusId) -> AudioError {
    AudioError::InvalidBus(id.raw().to_string())
}

fn channel_level(levels: &[f32], channels: u32, channel: usize) -> Result<f32, AudioError> {
    levels
        .iter()
        .take(channels as usize)
        .nth(channel)
        .copied()
        .ok_or(AudioError::InvalidParameter {
            name: "channel",
            reason: "the bus has fewer channels",
        })
}

impl AudioBus {
    fn info<R>(&self, ctx: &ScriptCtx<'_>, read: impl FnOnce(&BusInfo) -> R) -> Result<R, AudioError> {
        read_mixer(ctx, |mixer| {
            mixer.bus(self.id).map(read).ok_or_else(|| unknown(self.id))
        })
    }

    fn meter(&self, ctx: &ScriptCtx<'_>) -> Result<BusMeterSnapshot, AudioError> {
        read_mixer(ctx, |mixer| mixer.bus_meter(self.id).ok_or_else(|| unknown(self.id)))
    }

    /// The path of the bus from the master.
    pub fn path(&self, ctx: &ScriptCtx<'_>) -> Result<String, AudioError> {
        self.info(ctx, |bus| bus.path.clone())
    }

    /// The bus this one mixes into, `None` for the master.
    pub fn parent(&self, ctx: &ScriptCtx<'_>) -> Result<Option<AudioBus>, AudioError> {
        self.info(ctx, |bus| bus.parent.map(AudioBus::of))
    }

    /// The VCA that controls this bus, or `None`.
    pub fn vca(&self, ctx: &ScriptCtx<'_>) -> Result<Option<AudioVca>, AudioError> {
        self.info(ctx, |bus| bus.vca.map(AudioVca::of))
    }

    /// Output channels of the last rendered block.
    pub fn channel_count(&self, ctx: &ScriptCtx<'_>) -> Result<usize, AudioError> {
        Ok(self.meter(ctx)?.channels as usize)
    }

    /// The highest peak of all channels in the last rendered block.
    pub fn peak_level(&self, ctx: &ScriptCtx<'_>) -> Result<f32, AudioError> {
        let meter = self.meter(ctx)?;
        Ok(meter
            .peak
            .iter()
            .take(meter.channels as usize)
            .copied()
            .fold(0.0, f32::max))
    }

    /// The RMS level over all channels in the last rendered block.
    pub fn rms_level(&self, ctx: &ScriptCtx<'_>) -> Result<f32, AudioError> {
        let meter = self.meter(ctx)?;
        let squares: f32 = meter
            .rms
            .iter()
            .take(meter.channels as usize)
            .map(|level| level * level)
            .sum();
        Ok((squares / meter.channels.max(1) as f32).sqrt())
    }

    /// The peak of one channel in the last rendered block.
    pub fn get_peak_level(&self, ctx: &ScriptCtx<'_>, channel: usize) -> Result<f32, AudioError> {
        let meter = self.meter(ctx)?;
        channel_level(&meter.peak, meter.channels, channel)
    }

    /// The RMS level of one channel in the last rendered block.
    pub fn get_rms_level(&self, ctx: &ScriptCtx<'_>, channel: usize) -> Result<f32, AudioError> {
        let meter = self.meter(ctx)?;
        channel_level(&meter.rms, meter.channels, channel)
    }

    /// Linear bus volume, where 1.0 is unity gain.
    pub fn volume(&self, ctx: &ScriptCtx<'_>) -> Result<f32, AudioError> {
        read_mixer(ctx, |mixer| mixer.bus_volume(self.id).ok_or_else(|| unknown(self.id)))
    }

    /// Set the linear volume at once (finite and non-negative).
    pub fn set_volume(&self, ctx: &mut ScriptCtx<'_>, volume: f32) -> Result<(), AudioError> {
        self.fade_volume_to(ctx, volume, AudioFade::IMMEDIATE)
    }

    /// Set the linear volume, reached over `fade`.
    pub fn fade_volume_to(&self, ctx: &mut ScriptCtx<'_>, volume: f32, fade: AudioFade) -> Result<(), AudioError> {
        write_mixer(ctx, |mixer| mixer.set_bus_volume(self.id, volume, fade))
    }

    /// Bus volume in decibels, -80 for a silent bus.
    pub fn volume_db(&self, ctx: &ScriptCtx<'_>) -> Result<f32, AudioError> {
        let volume = self.volume(ctx)?;
        Ok(if volume <= 0.0001 { -80.0 } else { 20.0 * volume.log10() })
    }

    /// Set the bus volume in decibels. Values at or below -80 dB are
    /// silent.
    pub fn set_volume_db(&self, ctx: &mut ScriptCtx<'_>, volume_db: f32) -> Result<(), AudioError> {
        self.set_volume(ctx, db_to_linear_clamped(volume_db))
    }

    /// Whether this bus is muted.
    pub fn muted(&self, ctx: &ScriptCtx<'_>) -> Result<bool, AudioError> {
        read_mixer(ctx, |mixer| mixer.bus_muted(self.id).ok_or_else(|| unknown(self.id)))
    }

    /// Mute or unmute this bus.
    pub fn set_muted(&self, ctx: &mut ScriptCtx<'_>, muted: bool) -> Result<(), AudioError> {
        write_mixer(ctx, |mixer| mixer.set_bus_muted(self.id, muted))
    }

    /// Whether this bus is in the solo set.
    pub fn soloed(&self, ctx: &ScriptCtx<'_>) -> Result<bool, AudioError> {
        read_mixer(ctx, |mixer| mixer.bus_soloed(self.id).ok_or_else(|| unknown(self.id)))
    }

    /// Include this bus, its descendants, incoming audio paths and returns
    /// in the solo set. Other voices keep advancing; mute and pause still
    /// apply.
    pub fn set_soloed(&self, ctx: &mut ScriptCtx<'_>, soloed: bool) -> Result<(), AudioError> {
        write_mixer(ctx, |mixer| mixer.set_bus_soloed(self.id, soloed))
    }

    /// Whether playback routed through this bus is paused.
    pub fn paused(&self, ctx: &ScriptCtx<'_>) -> Result<bool, AudioError> {
        read_mixer(ctx, |mixer| mixer.bus_paused(self.id).ok_or_else(|| unknown(self.id)))
    }

    /// Pause or resume playback routed through this bus.
    pub fn set_paused(&self, ctx: &mut ScriptCtx<'_>, paused: bool) -> Result<(), AudioError> {
        write_mixer(ctx, |mixer| mixer.set_bus_paused(self.id, paused))
    }

    /// Give this bus an HDR window, or take it away with `None`. The
    /// window keeps the reduction it holds, so a change while sounds play
    /// does not click.
    pub fn set_hdr(&self, ctx: &mut ScriptCtx<'_>, config: Option<AudioHdrConfig>) -> Result<(), AudioError> {
        write_audio(ctx, |state| state.set_bus_hdr(self.id, config))
    }

    /// The level this bus sends to `target`, zero without such a send.
    pub fn get_send_level(&self, ctx: &ScriptCtx<'_>, target: AudioBus, tap: AudioSendTap) -> Result<f32, AudioError> {
        read_mixer(ctx, |mixer| {
            for bus in [self.id, target.id] {
                mixer.bus(bus).ok_or_else(|| unknown(bus))?;
            }
            Ok(mixer.send_level(self.id, target.id, tap).unwrap_or(0.0))
        })
    }

    /// The modulator installed in `slot`, or `None` for an empty slot.
    pub fn get_modulator(&self, ctx: &ScriptCtx<'_>, slot: usize) -> Result<Option<AudioModulation>, AudioError> {
        read_mixer(ctx, |mixer| mixer.modulator_handle(self.id, slot))
    }

    /// How many effects this bus runs.
    pub fn effect_count(&self, ctx: &ScriptCtx<'_>) -> Result<usize, AudioError> {
        read_mixer(ctx, |mixer| mixer.effect_count(self.id))
    }

    /// The effect in `slot`.
    pub fn get_effect(&self, ctx: &ScriptCtx<'_>, slot: usize) -> Result<AudioEffect, AudioError> {
        read_mixer(ctx, |mixer| mixer.effect_handle(self.id, slot).ok_or_else(stale))
    }

    /// The summed processing delay of the effects, in output frames.
    pub fn effect_latency_frames(&self, ctx: &ScriptCtx<'_>) -> Result<usize, AudioError> {
        read_mixer(ctx, |mixer| {
            mixer.bus_effect_latency_frames(self.id).ok_or_else(|| unknown(self.id))
        })
    }
}
