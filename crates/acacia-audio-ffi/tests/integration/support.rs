//! Shared fixtures for the audio FFI tests.
//!
//! The entry points read their inputs out of world resources, so almost every
//! test starts from a world carrying some subset of them. The four constructors
//! here name that subset, which keeps each test honest about what it actually
//! depends on: a voice command needs nothing but `AudioState`, a bus edit also
//! needs `AudioMixer`, and only the global and playback surface reaches for
//! the config and the DSP clock.

use acacia_audio_clock::AudioClockInternal as _;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use acacia_audio::AudioCodec;
use acacia_audio::{
    Audio, AudioClip, AudioClock, AudioCommand, AudioMixer, AudioMixerSettings, AudioSource2D, AudioSource3D,
    engine::AudioState,
};
use acacia_audio_ffi::ffi_types::FfiAudioSource;
use acacia_audio_ffi::{
    FfiAudioPlayOptions, acacia_audio_memory_create, acacia_audio_memory_from_runtime, acacia_audio_memory_release,
    acacia_audio_play,
};
use acacia_core::AssetId;
use acacia_ecs::world::World;
use acacia_ecs::{WorldTransform2D, WorldTransform3D};
use acacia_ffi_abi::{Out, out_value};
use acacia_loader::handle::{Handle, UntypedHandle};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::assets::alloc_asset_handle;
use acacia_scripting_core::script_commands::{clear_commands, end_script_overlay, exit_deferred};
use crossbeam_channel::Receiver;

static INSPECTION_REGISTRY: Mutex<()> = Mutex::new(());

/// Holds the inspection registry for one test. The registry that keeps
/// captured inspection snapshots and live-edit results is one per process
/// and bounded at 16 entries, so a test that retains any holds this guard
/// while it does, and a test that fills the registry sees only its own.
pub fn hold_inspection_registry() -> MutexGuard<'static, ()> {
    INSPECTION_REGISTRY.lock().unwrap_or_else(PoisonError::into_inner)
}

pub struct MemoryHandle(pub u64);

pub fn independent_memory() -> MemoryHandle {
    MemoryHandle(written(|out| acacia_audio_memory_create(out)).unwrap())
}

pub fn runtime_memory() -> MemoryHandle {
    MemoryHandle(written(|out| acacia_audio_memory_from_runtime(out)).unwrap())
}

impl Drop for MemoryHandle {
    fn drop(&mut self) {
        assert_eq!(acacia_audio_memory_release(self.0), StatusCode::Ok);
    }
}

fn world_with_audio_state(config: &AudioMixerSettings) -> (World, Receiver<AudioCommand>) {
    let mut world = World::new();
    let (tx, rx) = crossbeam_channel::bounded(config.command_queue_capacity);
    world.insert_resource(AudioState::new(tx, config).into_audio());
    (world, rx)
}

/// A world carrying `AudioState` alone, which is all the voice entry points
/// read.
pub fn voice_world() -> (World, Receiver<AudioCommand>) {
    world_with_audio_state(&AudioMixerSettings::default())
}

/// A world that also carries the bus table the mixer entry points edit.
pub fn mixer_world() -> (World, Receiver<AudioCommand>) {
    let config = AudioMixerSettings::default();
    let (mut world, rx) = world_with_audio_state(&config);
    let mixer = AudioMixer::new(AudioState::of(&world.resource::<Audio>()).mixer_parts(), &config).unwrap();
    world.insert_resource(mixer);
    (world, rx)
}

/// A world carrying every resource the global, playback and listener entry
/// points reach for.
pub fn audio_world() -> (World, Receiver<AudioCommand>) {
    audio_world_with_queue_capacity(AudioMixerSettings::default().command_queue_capacity)
}

pub fn audio_world_with_queue_capacity(capacity: usize) -> (World, Receiver<AudioCommand>) {
    audio_world_with_config(AudioMixerSettings {
        command_queue_capacity: capacity,
        ..AudioMixerSettings::default()
    })
}

pub fn audio_world_with_config(config: AudioMixerSettings) -> (World, Receiver<AudioCommand>) {
    let (mut world, rx) = world_with_audio_state(&config);
    let mixer = AudioMixer::new(AudioState::of(&world.resource::<Audio>()).mixer_parts(), &config).unwrap();
    world.insert_resource(mixer);
    let clock = AudioState::of(&world.resource::<Audio>()).clock_handle();
    world.insert_resource(AudioClock::from_dsp(clock));
    world.insert_resource(config);
    (world, rx)
}

/// A world with the source and transform components registered, so the source
/// entry points can attach and position them.
pub fn source_world() -> (World, Receiver<AudioCommand>) {
    source_world_with_queue_capacity(AudioMixerSettings::default().command_queue_capacity)
}

pub fn source_world_with_queue_capacity(capacity: usize) -> (World, Receiver<AudioCommand>) {
    let config = AudioMixerSettings {
        command_queue_capacity: capacity,
        ..AudioMixerSettings::default()
    };
    let (mut world, rx) = world_with_audio_state(&config);
    world.register_component::<AudioSource3D>("AudioSource3D");
    world.register_component::<AudioSource2D>("AudioSource2D");
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    (world, rx)
}

/// What `export` wrote to a fresh output, or the status it failed with.
pub fn written<T: Copy + Default>(export: impl FnOnce(Out<'_, T>) -> StatusCode) -> Result<T, StatusCode> {
    match out_value(export) {
        (StatusCode::Ok, value) => Ok(value),
        (status, _) => Err(status),
    }
}

/// The status `export` returned and the output it left, starting from `before`.
pub fn kept<T: Copy>(before: T, export: impl FnOnce(Out<'_, T>) -> StatusCode) -> (StatusCode, T) {
    let mut out = before;
    let status = export(Out::from(&mut out));
    (status, out)
}

/// Source data an `FfiAudioSource` output starts from before an export
/// writes it.
pub fn blank_source_data() -> FfiAudioSource {
    FfiAudioSource {
        bus_id: 0,
        volume: 0.0,
        playback_rate: 0.0,
        tempo: 0.0,
        transpose_semitones: 0.0,
        time_stretch_quality: 0,
        listener_mask: 255,
        listener_blend: 0,
        pan: 0.0,
        min_distance: 0.0,
        max_distance: 0.0,
        falloff_model: 0,
        looping: 0,
        is_playing: 0,
        cone_enabled: 0,
        cone_inner_angle: std::f32::consts::TAU,
        cone_outer_angle: std::f32::consts::TAU,
        cone_outer_gain: 1.0,
        occlusion: 0.0,
        obstruction: 0.0,
    }
}

/// The voice `acacia_audio_play` starts for `asset`, or the status it failed
/// with.
pub fn play(asset: u64, options: Option<&FfiAudioPlayOptions>) -> Result<u32, StatusCode> {
    written(|out| {
        // SAFETY: the spatializer name, the markers and the curve are null with zero lengths.
        unsafe {
            acacia_audio_play(
                asset,
                options,
                std::ptr::null(),
                0,
                None,
                std::ptr::null(),
                0,
                None,
                None,
                None,
                std::ptr::null(),
                0,
                out,
            )
        }
    })
}

/// Drop any deferred-dispatch state a previous test left behind.
pub fn reset_dispatch_state() {
    exit_deferred();
    end_script_overlay();
    clear_commands();
}

/// Publish a tiny loaded buffer clip and return the raw handle the C ABI takes.
pub fn make_audio_handle() -> u64 {
    let handle = Handle::<AudioClip>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    assert!(acacia_loader::engine::handle_set_loaded(
        &handle,
        AudioClip::buffered(
            Arc::from([0.0f32, 0.0, 0.0, 0.0].as_slice()),
            48_000,
            2,
            2,
            2.0 / 48_000.0,
        )
    ));
    alloc_asset_handle(UntypedHandle::from_typed(&handle))
}

/// Publish a loaded streaming clip pointing at `path`.
pub fn make_streaming_audio_handle(path: PathBuf) -> u64 {
    let handle = Handle::<AudioClip>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    assert!(acacia_loader::engine::handle_set_loaded(
        &handle,
        acacia_audio_core::engine::streaming_clip(path, AudioCodec::Wav, 48_000, 2, 4, 4.0 / 48_000.0,)
    ));
    alloc_asset_handle(UntypedHandle::from_typed(&handle))
}

/// Build a silent PCM16 WAV image the streaming decoder can read.
pub fn generate_pcm16_wav_bytes(sample_rate: u32, channels: u16, frames: usize) -> Vec<u8> {
    let data_len = frames * channels as usize * 2;
    let mut bytes = Vec::with_capacity(44 + data_len);
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data_len as u32).to_le_bytes());
    bytes.extend_from_slice(b"WAVE");
    bytes.extend_from_slice(b"fmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&channels.to_le_bytes());
    bytes.extend_from_slice(&sample_rate.to_le_bytes());
    bytes.extend_from_slice(&(sample_rate * channels as u32 * 2).to_le_bytes());
    bytes.extend_from_slice(&(channels * 2).to_le_bytes());
    bytes.extend_from_slice(&16u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&(data_len as u32).to_le_bytes());
    bytes.resize(44 + data_len, 0);
    bytes
}

/// The C ABI value of the parameter at `index` of an effect of `kind`.
pub fn param(kind: acacia_audio::AudioEffectKind, index: usize) -> u32 {
    use acacia_audio_effects::AudioEffectParameterIdInternal as _;
    acacia_audio_effects::engine::effect_parameter(kind, index).code()
}
