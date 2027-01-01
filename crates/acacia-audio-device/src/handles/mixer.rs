//! How a script finds the buses and VCAs of the mixer, and blends snapshot
//! assets.

use acacia_audio_clock::AudioFade;
use acacia_audio_core::{AudioBusId, AudioError};
use acacia_audio_mixer::event::snapshot::AudioSnapshot;
use acacia_audio_mixer_control::control::internal::AudioMixerInternal;
use acacia_script_host::ctx::{AssetHandle, ScriptCtx};

use super::sealed::Sealed;
use super::{AudioBus, AudioVca};
use crate::AudioMixer;
use crate::engine::access::{read_mixer, resolve_loaded_asset, write_mixer};

impl Sealed for AudioMixer {}

/// The bus and VCA lookups of [`AudioMixer`] and its calls that take a snapshot
/// asset, the Rust twins of the statics on C# `AudioMixer`. The calls that take
/// the context use the `AudioMixer` resource.
pub trait AudioMixerScriptExt: Sealed {
    /// The master bus every other bus ends in.
    fn master_bus() -> AudioBus;

    /// The default music bus.
    fn music_bus() -> AudioBus;

    /// The default sound-effects bus.
    fn sfx_bus() -> AudioBus;

    /// The default voice/dialogue bus.
    fn voice_bus() -> AudioBus;

    /// The default user-interface bus.
    fn ui_bus() -> AudioBus;

    /// The handle of the bus a generated identifier names.
    fn get_bus(id: AudioBusId) -> AudioBus;

    /// The bus at `path`.
    fn get_bus_by_path(ctx: &ScriptCtx<'_>, path: &str) -> Result<AudioBus, AudioError>;

    /// The VCA called `name`.
    fn get_vca(ctx: &ScriptCtx<'_>, name: &str) -> Result<AudioVca, AudioError>;

    /// Every bus, the master first.
    fn get_all_buses(ctx: &ScriptCtx<'_>) -> Result<Vec<AudioBus>, AudioError>;

    /// Every VCA.
    fn get_all_vcas(ctx: &ScriptCtx<'_>) -> Result<Vec<AudioVca>, AudioError>;

    /// Register `snapshot` and blend it in, over its authored fade-in unless
    /// `fade` gives another one.
    fn activate_snapshot_asset(
        ctx: &mut ScriptCtx<'_>,
        snapshot: &AssetHandle<AudioSnapshot>,
        fade: impl Into<Option<AudioFade>>,
    ) -> Result<(), AudioError>;

    /// Blend `snapshot` out, over its authored fade-out unless `fade` gives
    /// another one.
    fn deactivate_snapshot_asset(
        ctx: &mut ScriptCtx<'_>,
        snapshot: &AssetHandle<AudioSnapshot>,
        fade: impl Into<Option<AudioFade>>,
    ) -> Result<(), AudioError>;
}

impl AudioMixerScriptExt for AudioMixer {
    fn master_bus() -> AudioBus {
        AudioBus::of(AudioBusId::MASTER)
    }

    fn music_bus() -> AudioBus {
        AudioBus::of(AudioBusId::MUSIC)
    }

    fn sfx_bus() -> AudioBus {
        AudioBus::of(AudioBusId::SFX)
    }

    fn voice_bus() -> AudioBus {
        AudioBus::of(AudioBusId::VOICE)
    }

    fn ui_bus() -> AudioBus {
        AudioBus::of(AudioBusId::UI)
    }

    fn get_bus(id: AudioBusId) -> AudioBus {
        AudioBus::of(id)
    }

    fn get_bus_by_path(ctx: &ScriptCtx<'_>, path: &str) -> Result<AudioBus, AudioError> {
        read_mixer(ctx, |mixer| {
            mixer
                .find_bus(path)
                .map(AudioBus::of)
                .ok_or_else(|| AudioError::InvalidBus(path.to_owned()))
        })
    }

    fn get_vca(ctx: &ScriptCtx<'_>, name: &str) -> Result<AudioVca, AudioError> {
        read_mixer(ctx, |mixer| {
            mixer
                .find_vca(name)
                .map(AudioVca::of)
                .ok_or_else(|| AudioError::InvalidBus(name.to_owned()))
        })
    }

    fn get_all_buses(ctx: &ScriptCtx<'_>) -> Result<Vec<AudioBus>, AudioError> {
        read_mixer(ctx, |mixer| {
            Ok(mixer.buses().iter().map(|bus| AudioBus::of(bus.id)).collect())
        })
    }

    fn get_all_vcas(ctx: &ScriptCtx<'_>) -> Result<Vec<AudioVca>, AudioError> {
        read_mixer(ctx, |mixer| {
            Ok(mixer.vcas().iter().map(|vca| AudioVca::of(vca.id)).collect())
        })
    }

    fn activate_snapshot_asset(
        ctx: &mut ScriptCtx<'_>,
        snapshot: &AssetHandle<AudioSnapshot>,
        fade: impl Into<Option<AudioFade>>,
    ) -> Result<(), AudioError> {
        let snapshot = resolve_loaded_asset(snapshot, "snapshot")?;
        write_mixer(ctx, |mixer| {
            mixer.register_snapshot(&snapshot)?;
            mixer.activate_snapshot(&snapshot.name, fade)
        })
    }

    fn deactivate_snapshot_asset(
        ctx: &mut ScriptCtx<'_>,
        snapshot: &AssetHandle<AudioSnapshot>,
        fade: impl Into<Option<AudioFade>>,
    ) -> Result<(), AudioError> {
        let snapshot = resolve_loaded_asset(snapshot, "snapshot")?;
        write_mixer(ctx, |mixer| mixer.deactivate_snapshot(&snapshot.name, fade))
    }
}
