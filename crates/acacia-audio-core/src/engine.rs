//! What the other audio crates need of the audio option and document types.
//! Games cannot name this module.

use crate::channels;
use crate::{AudioAmbisonicFormat, AudioRenderState, AudioSpeaker};
use std::path::PathBuf;
use std::sync::Arc;

use crate::{AudioClip, AudioClipData, AudioClipLoadType, AudioClipMetadata, AudioCodec, AudioError};
use crate::{AudioInputPermission, AudioOwnerId, RuntimeAudioClip};

/// A clip of samples the engine decoded or rendered. A game makes a
/// [`crate::RuntimeAudioClip`].
pub trait AudioClipInternal: Sized {
    fn buffered(data: Arc<[f32]>, sample_rate: u32, channels: u16, frames: u64, duration: f64) -> Self;

    /// The clip as one a script made, such as a finished recording.
    fn into_runtime(self) -> RuntimeAudioClip;
}

impl AudioClipInternal for AudioClip {
    fn buffered(data: Arc<[f32]>, sample_rate: u32, channels: u16, frames: u64, duration: f64) -> Self {
        Self {
            metadata: Default::default(),
            load_type: AudioClipLoadType::Buffer,
            data: AudioClipData::Buffer(data),
            sample_rate,
            channels,
            frames,
            duration,
        }
    }

    fn into_runtime(self) -> RuntimeAudioClip {
        RuntimeAudioClip(self)
    }
}

/// What the file of `clip` says beside its samples.
pub fn clip_metadata(clip: &AudioClip) -> &Arc<AudioClipMetadata> {
    &clip.metadata
}

/// [`clip_metadata`], to replace or change it.
pub fn clip_metadata_mut(clip: &mut AudioClip) -> &mut Arc<AudioClipMetadata> {
    &mut clip.metadata
}

/// An id as the C ABI, a document or a table of the engine holds it. Games get
/// ids from the mixer and cannot build one.
pub trait RawId: Copy {
    type Raw;

    fn from_raw(raw: Self::Raw) -> Self;

    fn raw(self) -> Self::Raw;
}

/// The owner the tables of the engine hold as `code`, where zero is none.
pub fn owner_from_code(code: u64) -> Option<AudioOwnerId> {
    (code != 0).then(|| AudioOwnerId::from_raw(code))
}

/// What the tables of the engine hold for `owner`.
pub fn owner_code(owner: Option<AudioOwnerId>) -> u64 {
    owner.map_or(0, AudioOwnerId::raw)
}

/// Options or a document the engine refuses unless every value is usable.
pub trait Validate {
    fn validate(&self) -> Result<(), AudioError>;
}

/// Options whose limits depend on `Context`, the sample rate or the format they
/// are used with.
pub trait ValidateAt<Context> {
    /// What the check works out on the way, such as the frames per block.
    type Output;

    fn validate_at(&self, context: Context) -> Result<Self::Output, AudioError>;
}

/// A document that names other assets.
pub trait AssetReferences {
    fn asset_references(&self) -> impl Iterator<Item = &str>;

    /// The same references for an importer that rewrites them. A reference
    /// that is not set is left out.
    fn asset_references_mut(&mut self) -> Vec<&mut String>;
}

/// The decoded samples a clip holds, or where its encoded bytes are.
pub fn clip_data(clip: &AudioClip) -> &AudioClipData {
    &clip.data
}

pub fn clip_data_mut(clip: &mut AudioClip) -> &mut AudioClipData {
    &mut clip.data
}

/// A clip whose metadata the caller has already admitted to its memory budget.
/// `load_type` can disagree with `data`; `load_type_matches_data` tells.
pub fn clip_with_metadata(
    metadata: Arc<AudioClipMetadata>,
    load_type: AudioClipLoadType,
    data: AudioClipData,
    sample_rate: u32,
    channels: u16,
    frames: u64,
    duration: f64,
) -> AudioClip {
    AudioClip {
        metadata,
        load_type,
        data,
        sample_rate,
        channels,
        frames,
        duration,
    }
}

/// A clip decoded from the file at `path` while it plays.
pub fn streaming_clip(
    path: PathBuf,
    codec: AudioCodec,
    sample_rate: u32,
    channels: u16,
    frames: u64,
    duration: f64,
) -> AudioClip {
    streaming(path, codec, None, sample_rate, channels, frames, duration)
}

/// A clip decoded from `encoded` while it plays. `path` names its source.
pub fn streaming_encoded_clip(
    path: PathBuf,
    codec: AudioCodec,
    encoded: Arc<[u8]>,
    sample_rate: u32,
    channels: u16,
    frames: u64,
    duration: f64,
) -> AudioClip {
    streaming(path, codec, Some(encoded), sample_rate, channels, frames, duration)
}

fn streaming(
    path: PathBuf,
    codec: AudioCodec,
    encoded: Option<Arc<[u8]>>,
    sample_rate: u32,
    channels: u16,
    frames: u64,
    duration: f64,
) -> AudioClip {
    AudioClip {
        metadata: Default::default(),
        load_type: AudioClipLoadType::Streaming,
        data: AudioClipData::Streaming {
            path: path.into(),
            codec,
            encoded,
        },
        sample_rate,
        channels,
        frames,
        duration,
    }
}

pub fn load_type_matches_data(clip: &AudioClip) -> bool {
    clip.load_type == clip.data.load_type()
}

/// The C ABI value of a permission, which the C# `AudioInputPermission` shares.
pub const fn permission_code(permission: AudioInputPermission) -> u8 {
    match permission {
        AudioInputPermission::Undetermined => 0,
        AudioInputPermission::Pending => 1,
        AudioInputPermission::Granted => 2,
        AudioInputPermission::Denied => 3,
    }
}

/// The speaker with this C ABI id.
pub fn speaker_from_id(id: u8) -> Result<AudioSpeaker, AudioError> {
    AudioSpeaker::ALL
        .get(usize::from(id))
        .copied()
        .ok_or_else(|| channels::invalid("unknown speaker"))
}

/// The format with this C ABI id.
pub fn ambisonic_format_from_id(id: u8) -> Result<AudioAmbisonicFormat, AudioError> {
    match id {
        0 => Ok(AudioAmbisonicFormat::Ambix),
        1 => Ok(AudioAmbisonicFormat::Fuma),
        _ => Err(channels::ambisonics::invalid("unknown first-order ambisonic format")),
    }
}

/// The state a render thread published as `code`.
pub fn render_state_from_code(code: u8) -> AudioRenderState {
    match code {
        0 => AudioRenderState::Pending,
        1 => AudioRenderState::Scheduled,
        2 => AudioRenderState::Playing,
        3 => AudioRenderState::Paused,
        4 => AudioRenderState::Stopping,
        5 => AudioRenderState::Finished,
        6 => AudioRenderState::Stopped,
        7 => AudioRenderState::Rejected,
        9 => AudioRenderState::Virtualized,
        _ => AudioRenderState::Evicted,
    }
}
