use std::path::Path;
use std::sync::Arc;

use acacia_audio::{
    AttenuationModel, AudioClip, AudioClipData, AudioCodec, AudioCommand, AudioConfig,
    AudioDecoder, AudioListener2D, AudioListener3D, AudioMixerState, AudioSourceKey,
    AudioSourceSettings, AudioState, BusId, DspClock, SpatialParams, VirtualVoice, VoiceId,
    VoiceSource, VoiceState,
};
use acacia_ecs::World;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{
    read_resource_optional, read_world as with_world, write_world as with_world_mut,
};
use acacia_scripting_core::script_commands;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::{FfiEntity, FfiVec2, FfiVec3};
use glam::Vec3;

use crate::ffi::asset::loaded_asset;

const PLAY_OPT_BUS: u32 = 1 << 0;
const PLAY_OPT_VOLUME: u32 = 1 << 1;
const PLAY_OPT_PITCH: u32 = 1 << 2;
const PLAY_OPT_PAN: u32 = 1 << 3;
const PLAY_OPT_START_TIME: u32 = 1 << 4;
const PLAY_OPT_LOOP: u32 = 1 << 5;
const PLAY_OPT_PRIORITY: u32 = 1 << 6;
const PLAY_OPT_FADE_IN: u32 = 1 << 7;
const PLAY_OPT_ATTENUATION: u32 = 1 << 8;
const AUDIO_LISTENER3D_VOLUME_KEY: &str = "acacia.audio_listener3d.volume";
const AUDIO_LISTENER2D_VOLUME_KEY: &str = "acacia.audio_listener2d.volume";
const FFI_ERROR_BOOL: u8 = 255;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StreamingDecodeMode {
    DecodeOnPlay,
}

pub(crate) const STREAMING_DECODE_MODE: StreamingDecodeMode = StreamingDecodeMode::DecodeOnPlay;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct FfiAudioPlayOptions {
    pub flags: u32,
    pub bus_id: u32,
    pub volume: f32,
    pub pitch: f32,
    pub pan: f32,
    pub start_time: f32,
    pub loop_enabled: u8,
    pub priority: u8,
    pub attenuation_mode: u8,
    pub fade_in_seconds: f32,
    pub attenuation_min_distance: f32,
    pub attenuation_max_distance: f32,
}

#[derive(Clone, Debug)]
pub(crate) struct ResolvedAudioPlayOptions {
    bus: BusId,
    volume: f32,
    pitch: f32,
    pan: f32,
    looping: bool,
    priority: u8,
    start_seconds: f32,
    fade_in_seconds: f32,
    attenuation: Option<ResolvedAttenuation>,
}

#[derive(Clone, Debug)]
pub(crate) struct ResolvedAudioClip {
    data: Arc<[f32]>,
    sample_rate: u32,
    channels: u16,
    source: VoiceSource,
}

#[derive(Clone, Debug)]
pub(crate) struct ResolvedAttenuation {
    min_distance: f32,
    max_distance: f32,
    model: AttenuationModel,
}

impl Default for ResolvedAudioPlayOptions {
    fn default() -> Self {
        Self {
            bus: BusId(0),
            volume: 1.0,
            pitch: 1.0,
            pan: 0.0,
            looping: false,
            priority: 128,
            start_seconds: 0.0,
            fade_in_seconds: 0.0,
            attenuation: None,
        }
    }
}

pub(crate) unsafe fn resolve_play_options(
    options: *const FfiAudioPlayOptions,
    defaults: Option<&AudioSourceSettings>,
    force_spatial: bool,
) -> ResolvedAudioPlayOptions {
    let mut resolved = ResolvedAudioPlayOptions::default();
    if let Some(defaults) = defaults {
        resolved.bus = defaults.bus;
        resolved.volume = defaults.volume;
        resolved.pitch = defaults.pitch;
        resolved.pan = defaults.pan;
        resolved.looping = defaults.loop_enabled;
        resolved.attenuation = Some(ResolvedAttenuation {
            min_distance: defaults.min_distance,
            max_distance: defaults.max_distance,
            model: defaults.attenuation_model.clone(),
        });
    } else if force_spatial {
        resolved.attenuation = Some(ResolvedAttenuation {
            min_distance: 1.0,
            max_distance: 100.0,
            model: AttenuationModel::InverseSquared,
        });
    }

    if options.is_null() {
        return resolved;
    }

    let ffi = *options;
    if ffi.flags & PLAY_OPT_BUS != 0 {
        resolved.bus = BusId(ffi.bus_id);
    }
    if ffi.flags & PLAY_OPT_VOLUME != 0 {
        resolved.volume = ffi.volume;
    }
    if ffi.flags & PLAY_OPT_PITCH != 0 {
        resolved.pitch = ffi.pitch;
    }
    if ffi.flags & PLAY_OPT_PAN != 0 {
        resolved.pan = ffi.pan;
    }
    if ffi.flags & PLAY_OPT_LOOP != 0 {
        resolved.looping = ffi.loop_enabled != 0;
    }
    if ffi.flags & PLAY_OPT_PRIORITY != 0 {
        resolved.priority = ffi.priority;
    }
    if ffi.flags & PLAY_OPT_START_TIME != 0 && ffi.start_time.is_finite() && ffi.start_time > 0.0 {
        resolved.start_seconds = ffi.start_time;
    }
    if ffi.flags & PLAY_OPT_ATTENUATION != 0 {
        let min_distance = if ffi.attenuation_min_distance > 0.0 {
            ffi.attenuation_min_distance
        } else {
            1.0
        };
        let max_distance = if ffi.attenuation_max_distance > min_distance {
            ffi.attenuation_max_distance
        } else {
            100.0
        };
        resolved.attenuation = Some(ResolvedAttenuation {
            min_distance,
            max_distance,
            model: attenuation_model_from_u8(ffi.attenuation_mode),
        });
    }
    if ffi.flags & PLAY_OPT_FADE_IN != 0 {
        resolved.fade_in_seconds = if ffi.fade_in_seconds.is_finite() && ffi.fade_in_seconds > 0.0 {
            ffi.fade_in_seconds
        } else {
            0.0
        };
    }

    resolved
}

fn attenuation_model_from_u8(value: u8) -> AttenuationModel {
    match value {
        0 => AttenuationModel::Linear,
        1 => AttenuationModel::Inverse,
        2 => AttenuationModel::InverseSquared,
        3 => AttenuationModel::Logarithmic,
        _ => AttenuationModel::InverseSquared,
    }
}

pub(crate) fn resolve_audio_clip_handle(handle: u64) -> Result<ResolvedAudioClip, StatusCode> {
    if handle == 0 {
        set_last_error("audio asset handle is empty");
        return Err(StatusCode::InvalidArgument);
    }

    let Some(clip) = loaded_asset::<AudioClip>(handle) else {
        set_last_error("audio asset handle is not a loaded AudioClipAsset");
        return Err(StatusCode::InvalidArgument);
    };

    resolve_audio_clip_asset(&clip)
}

pub(crate) fn resolve_audio_clip_asset(clip: &AudioClip) -> Result<ResolvedAudioClip, StatusCode> {
    if !clip.load_type_matches_data() {
        set_last_error("audio clip load type does not match clip data");
        return Err(StatusCode::InvalidArgument);
    }

    match &clip.data {
        AudioClipData::Buffer(data) => Ok(ResolvedAudioClip {
            data: Arc::clone(data),
            sample_rate: clip.sample_rate,
            channels: clip.channels,
            source: VoiceSource::Buffer,
        }),
        AudioClipData::Streaming {
            path,
            codec,
            encoded,
        } => resolve_streaming_audio_clip(path, *codec, encoded.as_deref()),
    }
}

fn resolve_streaming_audio_clip(
    path: &Path,
    codec: AudioCodec,
    encoded: Option<&[u8]>,
) -> Result<ResolvedAudioClip, StatusCode> {
    match STREAMING_DECODE_MODE {
        StreamingDecodeMode::DecodeOnPlay => {
            resolve_decode_on_play_streaming_audio_clip(path, codec, encoded)
        }
    }
}

fn resolve_decode_on_play_streaming_audio_clip(
    path: &Path,
    codec: AudioCodec,
    encoded: Option<&[u8]>,
) -> Result<ResolvedAudioClip, StatusCode> {
    let owned_bytes;
    let bytes = if let Some(encoded) = encoded {
        encoded
    } else {
        owned_bytes = std::fs::read(path).map_err(|err| {
            set_last_error(&format!(
                "streaming audio clip file '{}' could not be read: {err}",
                path.display()
            ));
            StatusCode::InvalidArgument
        })?;
        &owned_bytes
    };

    match codec {
        AudioCodec::Wav => {
            decode_streaming_audio_decoder(acacia_audio::stream::wav::WavDecoder::new(&bytes), path)
        }
        AudioCodec::Vorbis => decode_streaming_audio_decoder(
            acacia_audio::stream::vorbis::VorbisDecoder::new(&bytes),
            path,
        ),
    }
}

fn decode_streaming_audio_decoder<D>(
    decoder: Result<D, acacia_audio::AudioError>,
    path: &Path,
) -> Result<ResolvedAudioClip, StatusCode>
where
    D: AudioDecoder,
{
    let mut decoder = decoder.map_err(|err| {
        set_last_error(&format!(
            "streaming audio clip file '{}' could not be decoded: {err}",
            path.display()
        ));
        StatusCode::InvalidArgument
    })?;
    let sample_rate = decoder.sample_rate();
    let channels = decoder.channels();
    if sample_rate == 0 || channels == 0 {
        set_last_error("streaming audio clip has invalid format metadata");
        return Err(StatusCode::InvalidArgument);
    }

    let channels_usize = channels as usize;
    let mut samples = if let Some(total_frames) = decoder.total_frames() {
        let total_frames_usize = usize::try_from(total_frames).map_err(|_| {
            set_last_error("streaming audio clip is too large to decode");
            StatusCode::InvalidArgument
        })?;
        let total_samples = total_frames
            .checked_mul(channels as u64)
            .and_then(|samples| usize::try_from(samples).ok())
            .ok_or_else(|| {
                set_last_error("streaming audio clip is too large to decode");
                StatusCode::InvalidArgument
            })?;
        let mut output = vec![0.0; total_samples];
        let decoded_frames = decoder.decode(&mut output, total_frames_usize);
        output.truncate(decoded_frames * channels_usize);
        output
    } else {
        let mut output = Vec::new();
        let mut chunk = vec![0.0; 4096 * channels_usize];
        loop {
            let decoded_frames = decoder.decode(&mut chunk, 4096);
            if decoded_frames == 0 {
                break;
            }
            output.extend_from_slice(&chunk[..decoded_frames * channels_usize]);
        }
        output
    };

    samples.shrink_to_fit();
    Ok(ResolvedAudioClip {
        data: Arc::from(samples.into_boxed_slice()),
        sample_rate,
        channels,
        source: VoiceSource::Streaming,
    })
}

pub(crate) fn play_resolved_voice(
    world: &mut World,
    clip: ResolvedAudioClip,
    options: ResolvedAudioPlayOptions,
    position: Option<Vec3>,
    track_source: Option<AudioSourceKey>,
) -> Result<VoiceId, StatusCode> {
    if clip.channels == 0 || clip.sample_rate == 0 {
        set_last_error("audio clip has invalid format metadata");
        return Err(StatusCode::InvalidArgument);
    }

    let start_frame = if options.start_seconds > 0.0 {
        (options.start_seconds * clip.sample_rate as f32) as u64
    } else {
        0
    };
    let fade_in_samples = if options.fade_in_seconds > 0.0 {
        (options.fade_in_seconds * clip.sample_rate as f32) as u32
    } else {
        0
    };
    let spatial = position.and_then(|position| {
        options
            .attenuation
            .clone()
            .map(|attenuation| SpatialParams {
                position,
                velocity: Vec3::ZERO,
                min_distance: attenuation.min_distance,
                max_distance: attenuation.max_distance,
                attenuation_model: attenuation.model,
            })
    });
    let voice_position = position.unwrap_or(Vec3::ZERO);
    let (min_distance, max_distance, attenuation_model) = options
        .attenuation
        .clone()
        .map(|attenuation| {
            (
                attenuation.min_distance,
                attenuation.max_distance,
                attenuation.model,
            )
        })
        .unwrap_or((1.0, 100.0, AttenuationModel::Linear));

    let state = world.resource_mut::<AudioState>();
    let default_voice = VirtualVoice {
        id: VoiceId(0),
        position: voice_position,
        velocity: Vec3::ZERO,
        volume: options.volume,
        pitch: options.pitch,
        pan: options.pan,
        priority: options.priority,
        min_distance,
        max_distance,
        attenuation_model,
        state: VoiceState::Playing,
        bus: options.bus,
        playback_position: start_frame,
    };

    let voice_id = match state.voice_pool.allocate(default_voice) {
        Some(id) => id,
        None => {
            set_last_error("voice pool at capacity");
            return Err(StatusCode::InternalError);
        }
    };

    if state
        .command_tx
        .send(AudioCommand::PlayVoice {
            voice_id,
            source: clip.source,
            bus: options.bus,
            priority: options.priority,
            clip_data: clip.data,
            clip_sample_rate: clip.sample_rate,
            clip_channels: clip.channels,
            start_frame,
            fade_in_samples,
            volume: options.volume,
            pitch: options.pitch,
            pan: options.pan,
            looping: options.looping,
            spatial,
        })
        .is_err()
    {
        state.voice_pool.free(voice_id);
        set_last_error("audio command channel closed");
        return Err(StatusCode::InternalError);
    }

    if let Some(source_key) = track_source {
        state
            .tracked_audio_sources
            .entry(source_key)
            .or_default()
            .push(voice_id);
    }

    Ok(voice_id)
}

/// Play a non-spatial audio asset and return a voice id.
///
/// # Safety
///
/// `asset_handle` must be a loaded AudioClipAsset handle.
/// `options` may be null or point to `FfiAudioPlayOptions`.
/// `out_voice_id` must point to a writable `u32`.
#[no_mangle]
pub unsafe extern "C" fn acacia_audio_play(
    asset_handle: u64,
    options: *const FfiAudioPlayOptions,
    out_voice_id: *mut u32,
) -> StatusCode {
    if out_voice_id.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    let clip = match resolve_audio_clip_handle(asset_handle) {
        Ok(clip) => clip,
        Err(status) => return status,
    };

    match with_world_mut(|world| {
        let resolved = unsafe { resolve_play_options(options, None, false) };
        match play_resolved_voice(world, clip, resolved, None, None) {
            Ok(voice_id) => {
                unsafe { *out_voice_id = voice_id.0 };
                StatusCode::Ok
            }
            Err(status) => status,
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

fn play_spatial_audio_at(
    asset_handle: u64,
    position: Vec3,
    options: *const FfiAudioPlayOptions,
    out_voice_id: *mut u32,
) -> StatusCode {
    if out_voice_id.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    let clip = match resolve_audio_clip_handle(asset_handle) {
        Ok(clip) => clip,
        Err(status) => return status,
    };

    match with_world_mut(|world| {
        let resolved = unsafe { resolve_play_options(options, None, true) };
        match play_resolved_voice(world, clip, resolved, Some(position), None) {
            Ok(voice_id) => {
                unsafe { *out_voice_id = voice_id.0 };
                StatusCode::Ok
            }
            Err(status) => status,
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Play a spatial audio asset at a world position and return a voice id.
///
/// # Safety
///
/// `asset_handle` must be a loaded AudioClipAsset handle.
/// `options` may be null or point to `FfiAudioPlayOptions`.
/// `out_voice_id` must point to a writable `u32`.
#[no_mangle]
pub unsafe extern "C" fn acacia_audio_play_at(
    asset_handle: u64,
    position: FfiVec3,
    options: *const FfiAudioPlayOptions,
    out_voice_id: *mut u32,
) -> StatusCode {
    let pos = Vec3::new(position.x, position.y, position.z);
    play_spatial_audio_at(asset_handle, pos, options, out_voice_id)
}

/// Play a 2D spatial audio asset at a world position and return a voice id.
///
/// # Safety
///
/// `asset_handle` must be a loaded AudioClipAsset handle.
/// `options` may be null or point to `FfiAudioPlayOptions`.
/// `out_voice_id` must point to a writable `u32`.
#[no_mangle]
pub unsafe extern "C" fn acacia_audio_play_at_2d(
    asset_handle: u64,
    position: FfiVec2,
    options: *const FfiAudioPlayOptions,
    out_voice_id: *mut u32,
) -> StatusCode {
    let pos = Vec3::new(position.x, position.y, 0.0);
    play_spatial_audio_at(asset_handle, pos, options, out_voice_id)
}

/// Get the master volume (0.0 to 1.0).
#[no_mangle]
pub extern "C" fn acacia_audio_get_master_volume() -> f32 {
    match read_resource_optional::<AudioMixerState, _>(|mixer| mixer.master_volume) {
        Some(Some(volume)) => volume,
        Some(None) => {
            set_last_error("AudioMixerState resource not found");
            f32::NAN
        }
        None => {
            set_last_error("no world pointer set");
            f32::NAN
        }
    }
}

/// Set the master volume.
#[no_mangle]
pub extern "C" fn acacia_audio_set_master_volume(volume: f32) -> StatusCode {
    if !volume.is_finite() || !(0.0..=1.0).contains(&volume) {
        set_last_error("master volume must be finite and in the range 0..=1");
        return StatusCode::InvalidArgument;
    }
    match with_world_mut(|world| {
        let state = world.resource_mut::<AudioState>();
        if state
            .command_tx
            .send(AudioCommand::SetMasterVolume { volume })
            .is_err()
        {
            set_last_error("audio command channel closed");
            return StatusCode::InternalError;
        }
        world.resource_mut::<AudioMixerState>().master_volume = volume;
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Check if the audio DSP clock is paused.
#[no_mangle]
pub extern "C" fn acacia_audio_get_paused() -> u8 {
    match read_resource_optional::<DspClock, _>(|clock| if clock.is_paused() { 1u8 } else { 0u8 }) {
        Some(Some(paused)) => paused,
        Some(None) => {
            set_last_error("DspClock resource not found");
            FFI_ERROR_BOOL
        }
        None => {
            set_last_error("no world pointer set");
            FFI_ERROR_BOOL
        }
    }
}

/// Pause or resume the audio DSP clock.
#[no_mangle]
pub extern "C" fn acacia_audio_set_paused(paused: u8) -> StatusCode {
    if paused > 1 {
        set_last_error("paused must be 0 or 1");
        return StatusCode::InvalidArgument;
    }
    match with_world_mut(|world| {
        let is_paused = paused != 0;
        let state = world.resource_mut::<AudioState>();
        if state
            .command_tx
            .send(AudioCommand::SetDspClockPause { paused: is_paused })
            .is_err()
        {
            set_last_error("audio command channel closed");
            return StatusCode::InternalError;
        }
        world.resource::<DspClock>().set_paused(is_paused);
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Get the speed of sound in m/s.
#[no_mangle]
pub extern "C" fn acacia_audio_get_speed_of_sound() -> f32 {
    match read_resource_optional::<AudioConfig, _>(|config| config.speed_of_sound) {
        Some(Some(speed)) => speed,
        Some(None) => {
            set_last_error("AudioConfig resource not found");
            f32::NAN
        }
        None => {
            set_last_error("no world pointer set");
            f32::NAN
        }
    }
}

/// Set the speed of sound.
#[no_mangle]
pub extern "C" fn acacia_audio_set_speed_of_sound(speed: f32) -> StatusCode {
    if !speed.is_finite() || speed <= 0.0 {
        set_last_error("speed of sound must be positive and finite");
        return StatusCode::InvalidArgument;
    }
    match with_world_mut(|world| {
        // Persist on the config (read back by get_speed_of_sound and settings)
        // and forward to the running mixer so the doppler shift uses the value.
        world.resource_mut::<AudioConfig>().speed_of_sound = speed;
        if world
            .resource::<AudioState>()
            .command_tx
            .send(AudioCommand::SetSpeedOfSound { speed })
            .is_err()
        {
            set_last_error("audio command channel closed");
            return StatusCode::InternalError;
        }
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Get the current DSP time in seconds.
#[no_mangle]
pub extern "C" fn acacia_audio_get_dsp_time() -> f64 {
    match read_resource_optional::<DspClock, _>(DspClock::current_seconds) {
        Some(Some(time)) => time,
        Some(None) => {
            set_last_error("DspClock resource not found");
            f64::NAN
        }
        None => {
            set_last_error("no world pointer set");
            f64::NAN
        }
    }
}

fn audio_listener_get_volume<T>(entity: FfiEntity, overlay_key: &'static str) -> f32
where
    T: acacia_ecs::Component + AudioListenerVolume,
{
    with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if let Some(volume) = script_commands::overlay_get_value(e, overlay_key) {
            return volume;
        }
        match world.get_component::<T>(e) {
            Some(listener) => listener.volume(),
            None => {
                set_last_error("entity does not have audio listener component");
                f32::NAN
            }
        }
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        f32::NAN
    })
}

fn audio_listener_set_volume<T>(
    entity: FfiEntity,
    volume: f32,
    overlay_key: &'static str,
    component_name: &'static str,
) -> StatusCode
where
    T: acacia_ecs::Component + AudioListenerVolume,
{
    if !volume.is_finite() || volume < 0.0 {
        set_last_error("listener volume must be non-negative and finite");
        return StatusCode::InvalidArgument;
    }
    if script_commands::is_deferred() {
        return match with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            if world.get_component::<T>(e).is_none() {
                set_last_error(&format!("entity does not have {component_name} component"));
                return StatusCode::ComponentNotFound;
            }
            script_commands::overlay_record_value(e, overlay_key, volume);
            script_commands::push_world_command(move |world| {
                if let Some(listener) = world.get_component_mut::<T>(e) {
                    listener.set_volume(volume);
                }
            });
            StatusCode::Ok
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        };
    }

    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if let Some(listener) = world.get_component_mut::<T>(e) {
            listener.set_volume(volume);
            StatusCode::Ok
        } else {
            set_last_error(&format!("entity does not have {component_name} component"));
            StatusCode::ComponentNotFound
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

pub(crate) trait AudioListenerVolume {
    fn volume(&self) -> f32;
    fn set_volume(&mut self, volume: f32);
}

impl AudioListenerVolume for AudioListener3D {
    fn volume(&self) -> f32 {
        self.volume
    }

    fn set_volume(&mut self, volume: f32) {
        self.volume = volume;
    }
}

impl AudioListenerVolume for AudioListener2D {
    fn volume(&self) -> f32 {
        self.volume
    }

    fn set_volume(&mut self, volume: f32) {
        self.volume = volume;
    }
}

/// Get the AudioListener3D volume for an entity.
#[no_mangle]
pub extern "C" fn acacia_audio_listener3d_get_volume(entity: FfiEntity) -> f32 {
    audio_listener_get_volume::<AudioListener3D>(entity, AUDIO_LISTENER3D_VOLUME_KEY)
}

/// Set the AudioListener3D volume for an entity.
#[no_mangle]
pub extern "C" fn acacia_audio_listener3d_set_volume(entity: FfiEntity, volume: f32) -> StatusCode {
    audio_listener_set_volume::<AudioListener3D>(
        entity,
        volume,
        AUDIO_LISTENER3D_VOLUME_KEY,
        "AudioListener3D",
    )
}

/// Get the AudioListener2D volume for an entity.
#[no_mangle]
pub extern "C" fn acacia_audio_listener2d_get_volume(entity: FfiEntity) -> f32 {
    audio_listener_get_volume::<AudioListener2D>(entity, AUDIO_LISTENER2D_VOLUME_KEY)
}

/// Set the AudioListener2D volume for an entity.
#[no_mangle]
pub extern "C" fn acacia_audio_listener2d_set_volume(entity: FfiEntity, volume: f32) -> StatusCode {
    audio_listener_set_volume::<AudioListener2D>(
        entity,
        volume,
        AUDIO_LISTENER2D_VOLUME_KEY,
        "AudioListener2D",
    )
}

#[cfg(test)]
mod tests {
    use acacia_audio::{AudioClip, AudioClipData, AudioClipLoadType, AudioCodec};
    use acacia_core::AssetId;
    use acacia_ecs::world::World;
    use acacia_loader::handle::{Handle, UntypedHandle};

    use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
    use acacia_scripting_core::script_commands::{
        begin_script_overlay, clear_world_commands, end_script_overlay, enter_deferred,
        exit_deferred, flush_world_commands, take_commands,
    };

    use super::*;

    fn setup_world() -> (World, crossbeam_channel::Receiver<AudioCommand>) {
        let mut world = World::new();
        let (tx, rx) = crossbeam_channel::unbounded();
        world.insert_resource(AudioState {
            command_tx: tx,
            voice_pool: acacia_audio::VoicePool::new(64),
            tracked_audio_sources: std::collections::HashMap::new(),
        });
        world.insert_resource(AudioConfig::default());
        world.insert_resource(AudioMixerState::new_from_config(&AudioConfig::default()));
        world.insert_resource(DspClock::new(48000));
        (world, rx)
    }

    fn reset_dispatch_state() {
        exit_deferred();
        end_script_overlay();
        let _ = take_commands();
        clear_world_commands();
    }

    fn make_audio_handle() -> u64 {
        let handle = Handle::<AudioClip>::new(AssetId::new());
        handle.set_loading();
        assert!(handle.set_loaded(AudioClip::buffered(
            Arc::from([0.0f32, 0.0, 0.0, 0.0].as_slice()),
            48_000,
            2,
            2,
            2.0 / 48_000.0,
        )));
        crate::ffi::asset::alloc_asset_handle(UntypedHandle::from_typed(&handle))
    }

    fn generate_pcm16_wav_bytes(sample_rate: u32, channels: u16, frames: usize) -> Vec<u8> {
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

    fn make_streaming_audio_handle(path: std::path::PathBuf) -> u64 {
        let handle = Handle::<AudioClip>::new(AssetId::new());
        handle.set_loading();
        assert!(handle.set_loaded(AudioClip::streaming(
            path,
            AudioCodec::Wav,
            48_000,
            2,
            4,
            4.0 / 48_000.0,
        )));
        crate::ffi::asset::alloc_asset_handle(UntypedHandle::from_typed(&handle))
    }

    #[test]
    fn master_volume_default() {
        let (mut world, _rx) = setup_world();
        set_world_ptr(&mut world as *mut World);
        assert_eq!(acacia_audio_get_master_volume(), 1.0);
        clear_world_ptr();
    }

    #[test]
    fn master_volume_set_and_get() {
        let (mut world, _rx) = setup_world();
        set_world_ptr(&mut world as *mut World);
        let status = acacia_audio_set_master_volume(0.5);
        assert_eq!(status, StatusCode::Ok);
        assert!((acacia_audio_get_master_volume() - 0.5).abs() < 1e-6);
        clear_world_ptr();
    }

    #[test]
    fn paused_default_false() {
        let (mut world, _rx) = setup_world();
        set_world_ptr(&mut world as *mut World);
        assert_eq!(acacia_audio_get_paused(), 0);
        clear_world_ptr();
    }

    #[test]
    fn paused_set_and_get() {
        let (mut world, _rx) = setup_world();
        set_world_ptr(&mut world as *mut World);
        let status = acacia_audio_set_paused(1);
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(acacia_audio_get_paused(), 1);
        clear_world_ptr();
    }

    #[test]
    fn speed_of_sound_default() {
        let (mut world, _rx) = setup_world();
        set_world_ptr(&mut world as *mut World);
        assert!((acacia_audio_get_speed_of_sound() - 343.0).abs() < 1e-6);
        clear_world_ptr();
    }

    #[test]
    fn speed_of_sound_set_and_get() {
        let (mut world, rx) = setup_world();
        set_world_ptr(&mut world as *mut World);
        let status = acacia_audio_set_speed_of_sound(330.0);
        assert_eq!(status, StatusCode::Ok);
        assert!((acacia_audio_get_speed_of_sound() - 330.0).abs() < 1e-6);

        // The value is also forwarded to the mixer so the doppler shift uses it.
        let mut saw_command = false;
        while let Ok(cmd) = rx.try_recv() {
            if let AudioCommand::SetSpeedOfSound { speed } = cmd {
                assert!((speed - 330.0).abs() < 1e-6);
                saw_command = true;
            }
        }
        assert!(
            saw_command,
            "set_speed_of_sound should send a mixer command"
        );
        clear_world_ptr();
    }

    #[test]
    fn dsp_time_default() {
        let (mut world, _rx) = setup_world();
        set_world_ptr(&mut world as *mut World);
        assert_eq!(acacia_audio_get_dsp_time(), 0.0);
        clear_world_ptr();
    }

    #[test]
    fn play_returns_voice_id_and_command_uses_clip_data() {
        let (mut world, rx) = setup_world();
        set_world_ptr(&mut world as *mut World);
        let handle = make_audio_handle();
        let mut voice_id: u32 = 0;
        let status = unsafe { acacia_audio_play(handle, std::ptr::null(), &mut voice_id) };
        assert_eq!(status, StatusCode::Ok);
        let command = rx.try_recv().unwrap();
        match command {
            AudioCommand::PlayVoice {
                clip_data,
                clip_sample_rate,
                clip_channels,
                ..
            } => {
                assert_eq!(clip_data.len(), 4);
                assert_eq!(clip_sample_rate, 48_000);
                assert_eq!(clip_channels, 2);
            }
            other => panic!("expected PlayVoice, got {other:?}"),
        }
        clear_world_ptr();
    }

    #[test]
    fn play_null_out_returns_invalid() {
        let (mut world, _rx) = setup_world();
        set_world_ptr(&mut world as *mut World);
        let handle = make_audio_handle();
        let status = unsafe { acacia_audio_play(handle, std::ptr::null(), std::ptr::null_mut()) };
        assert_eq!(status, StatusCode::InvalidArgument);
        clear_world_ptr();
    }

    #[test]
    fn play_invalid_handle_returns_invalid() {
        let (mut world, _rx) = setup_world();
        set_world_ptr(&mut world as *mut World);
        let mut voice_id: u32 = 0;
        let status = unsafe { acacia_audio_play(0, std::ptr::null(), &mut voice_id) };
        assert_eq!(status, StatusCode::InvalidArgument);
        clear_world_ptr();
    }

    #[test]
    fn play_rejects_clip_with_mismatched_load_type() {
        let (mut world, _rx) = setup_world();
        set_world_ptr(&mut world as *mut World);
        let handle = Handle::<AudioClip>::new(AssetId::new());
        handle.set_loading();
        assert!(handle.set_loaded(AudioClip {
            load_type: AudioClipLoadType::Streaming,
            data: AudioClipData::Buffer(Arc::from([0.0f32, 0.0].as_slice())),
            sample_rate: 48_000,
            channels: 1,
            frames: 2,
            duration: 2.0 / 48_000.0,
        }));
        let raw = crate::ffi::asset::alloc_asset_handle(UntypedHandle::from_typed(&handle));
        let mut voice_id = 0u32;
        let status = unsafe { acacia_audio_play(raw, std::ptr::null(), &mut voice_id) };

        assert_eq!(status, StatusCode::InvalidArgument);
        clear_world_ptr();
    }

    #[test]
    fn play_streaming_clip_decodes_and_uses_streaming_source() {
        let (mut world, rx) = setup_world();
        set_world_ptr(&mut world as *mut World);
        let path = std::env::temp_dir().join(format!("acacia-streaming-{}.wav", AssetId::new()));
        std::fs::write(&path, generate_pcm16_wav_bytes(48_000, 2, 4)).unwrap();
        let handle = make_streaming_audio_handle(path.clone());
        let mut voice_id: u32 = 0;
        let status = unsafe { acacia_audio_play(handle, std::ptr::null(), &mut voice_id) };

        assert_eq!(status, StatusCode::Ok);
        let command = rx.try_recv().unwrap();
        match command {
            AudioCommand::PlayVoice {
                source,
                clip_data,
                clip_sample_rate,
                clip_channels,
                ..
            } => {
                assert_eq!(source, VoiceSource::Streaming);
                assert_eq!(clip_data.len(), 8);
                assert_eq!(clip_sample_rate, 48_000);
                assert_eq!(clip_channels, 2);
            }
            other => panic!("expected streaming PlayVoice, got {other:?}"),
        }
        let _ = std::fs::remove_file(path);
        clear_world_ptr();
    }

    #[test]
    fn play_streaming_clip_can_decode_imported_encoded_bytes_without_source_file() {
        let (mut world, rx) = setup_world();
        set_world_ptr(&mut world as *mut World);
        let handle = Handle::<AudioClip>::new(AssetId::new());
        handle.set_loading();
        assert!(handle.set_loaded(AudioClip::streaming_encoded(
            std::path::PathBuf::from("missing-source.wav"),
            AudioCodec::Wav,
            Arc::from(generate_pcm16_wav_bytes(48_000, 2, 4).into_boxed_slice()),
            48_000,
            2,
            4,
            4.0 / 48_000.0,
        )));
        let raw = crate::ffi::asset::alloc_asset_handle(UntypedHandle::from_typed(&handle));
        let mut voice_id: u32 = 0;
        let status = unsafe { acacia_audio_play(raw, std::ptr::null(), &mut voice_id) };

        assert_eq!(status, StatusCode::Ok);
        let command = rx.try_recv().unwrap();
        match command {
            AudioCommand::PlayVoice {
                source, clip_data, ..
            } => {
                assert_eq!(source, VoiceSource::Streaming);
                assert_eq!(clip_data.len(), 8);
            }
            other => panic!("expected streaming PlayVoice, got {other:?}"),
        }
        clear_world_ptr();
    }

    #[test]
    fn streaming_decode_mode_is_explicit() {
        assert_eq!(STREAMING_DECODE_MODE, StreamingDecodeMode::DecodeOnPlay);
    }

    #[test]
    fn play_at_sends_spatial_command() {
        let (mut world, rx) = setup_world();
        set_world_ptr(&mut world as *mut World);
        let handle = make_audio_handle();
        let pos = FfiVec3 {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        };
        let mut voice_id: u32 = 0;
        let status = unsafe { acacia_audio_play_at(handle, pos, std::ptr::null(), &mut voice_id) };
        assert_eq!(status, StatusCode::Ok);
        let command = rx.try_recv().unwrap();
        match command {
            AudioCommand::PlayVoice {
                spatial: Some(spatial),
                ..
            } => assert_eq!(spatial.position, Vec3::new(1.0, 2.0, 3.0)),
            other => panic!("expected spatial PlayVoice, got {other:?}"),
        }
        clear_world_ptr();
    }

    #[test]
    fn play_at_2d_sends_spatial_command_on_xy_plane() {
        let (mut world, rx) = setup_world();
        set_world_ptr(&mut world as *mut World);
        let handle = make_audio_handle();
        let pos = FfiVec2 { x: -4.0, y: 5.5 };
        let mut voice_id: u32 = 0;
        let status =
            unsafe { acacia_audio_play_at_2d(handle, pos, std::ptr::null(), &mut voice_id) };
        assert_eq!(status, StatusCode::Ok);
        let command = rx.try_recv().unwrap();
        match command {
            AudioCommand::PlayVoice {
                spatial: Some(spatial),
                ..
            } => assert_eq!(spatial.position, Vec3::new(-4.0, 5.5, 0.0)),
            other => panic!("expected 2D spatial PlayVoice, got {other:?}"),
        }
        clear_world_ptr();
    }

    #[test]
    fn no_world_getters_return_error_sentinels() {
        clear_world_ptr();
        assert!(acacia_audio_get_master_volume().is_nan());
        assert_eq!(acacia_audio_get_paused(), FFI_ERROR_BOOL);
        assert!(acacia_audio_get_speed_of_sound().is_nan());
        assert!(acacia_audio_get_dsp_time().is_nan());
    }

    #[test]
    fn no_world_set_returns_error() {
        clear_world_ptr();
        assert_eq!(
            acacia_audio_set_master_volume(0.5),
            StatusCode::InternalError
        );
        assert_eq!(acacia_audio_set_paused(1), StatusCode::InternalError);
        assert_eq!(
            acacia_audio_set_speed_of_sound(330.0),
            StatusCode::InternalError
        );
    }

    #[test]
    fn listener_get_volume_returns_value() {
        let (mut world, _rx) = setup_world();
        world.register_component::<acacia_audio::AudioListener3D>("AudioListener3D");
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        with_world_mut(|w| {
            let e = acacia_core::Entity::from(entity);
            w.add_component(e, acacia_audio::AudioListener3D { volume: 0.6 });
        });

        assert!((acacia_audio_listener3d_get_volume(entity) - 0.6).abs() < f32::EPSILON);
        clear_world_ptr();
    }

    #[test]
    fn listener_get_volume_no_component_returns_nan() {
        let (mut world, _rx) = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        assert!(acacia_audio_listener3d_get_volume(entity).is_nan());
        clear_world_ptr();
    }

    #[test]
    fn listener_set_volume_updates_component() {
        let (mut world, _rx) = setup_world();
        world.register_component::<acacia_audio::AudioListener3D>("AudioListener3D");
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        with_world_mut(|w| {
            let e = acacia_core::Entity::from(entity);
            w.add_component(e, acacia_audio::AudioListener3D::default());
        });

        let status = acacia_audio_listener3d_set_volume(entity, 0.3);
        assert_eq!(status, StatusCode::Ok);
        assert!((acacia_audio_listener3d_get_volume(entity) - 0.3).abs() < f32::EPSILON);
        clear_world_ptr();
    }

    #[test]
    fn deferred_listener_volume_reads_through_and_flushes() {
        reset_dispatch_state();
        let (mut world, _rx) = setup_world();
        world.register_component::<acacia_audio::AudioListener3D>("AudioListener3D");
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        world.add_component(e, acacia_audio::AudioListener3D { volume: 0.25 });

        enter_deferred();
        begin_script_overlay();

        assert_eq!(
            acacia_audio_listener3d_set_volume(entity, 0.75),
            StatusCode::Ok
        );
        assert!((acacia_audio_listener3d_get_volume(entity) - 0.75).abs() < f32::EPSILON);
        assert!(
            (world
                .get_component::<acacia_audio::AudioListener3D>(e)
                .unwrap()
                .volume
                - 0.25)
                .abs()
                < f32::EPSILON
        );

        end_script_overlay();
        exit_deferred();
        flush_world_commands(&mut world);

        assert!(
            (world
                .get_component::<acacia_audio::AudioListener3D>(e)
                .unwrap()
                .volume
                - 0.75)
                .abs()
                < f32::EPSILON
        );

        reset_dispatch_state();
        clear_world_ptr();
    }

    #[test]
    fn listener_set_volume_no_component_returns_not_found() {
        let (mut world, _rx) = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        let status = acacia_audio_listener3d_set_volume(entity, 0.5);
        assert_eq!(status, StatusCode::ComponentNotFound);
        clear_world_ptr();
    }

    #[test]
    fn send_error_returns_internal_error() {
        let mut world = World::new();
        let (tx, rx) = crossbeam_channel::unbounded();
        world.insert_resource(AudioState {
            command_tx: tx,
            voice_pool: acacia_audio::VoicePool::new(64),
            tracked_audio_sources: std::collections::HashMap::new(),
        });
        world.insert_resource(AudioConfig::default());
        world.insert_resource(AudioMixerState::new_from_config(&AudioConfig::default()));
        world.insert_resource(DspClock::new(48000));
        drop(rx);

        set_world_ptr(&mut world as *mut World);

        let status = acacia_audio_set_master_volume(0.5);
        assert_eq!(status, StatusCode::InternalError);

        let status = acacia_audio_set_paused(1);
        assert_eq!(status, StatusCode::InternalError);

        let handle = make_audio_handle();
        let mut voice_id: u32 = 0;
        let status = unsafe { acacia_audio_play(handle, std::ptr::null(), &mut voice_id) };
        assert_eq!(status, StatusCode::InternalError);

        clear_world_ptr();
    }
}
