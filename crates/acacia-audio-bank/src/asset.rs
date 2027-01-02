use acacia_audio_core::engine::{Validate, clip_data};
use acacia_audio_event_model::engine::{event_definition, language_variants_definition};
use acacia_audio_spatial::engine::surface_material_definition;
use std::sync::Arc;

use acacia_core::{Asset, AssetId};
use acacia_loader::{Handle, UntypedHandle};

use acacia_audio_clock::ports::ControlHost;
use acacia_audio_core::{AudioClip, AudioClipData, AudioError};
use acacia_audio_event_model::{AudioEvent, schema::AudioLanguageVariants};
use acacia_audio_mixer::event::snapshot::AudioSnapshot;
use acacia_audio_source_graph::definition::AudioSourceGraphDefinition;
use acacia_audio_spatial::schema::AudioSurfaceMaterial;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[repr(u8)]
#[non_exhaustive]
pub enum AudioBankAssetKind {
    Clip,
    Event,
    SourceGraph,
    Snapshot,
    LanguageVariants,
    SurfaceMaterial,
}

/// An immutable loaded asset version. Its original identity is retained so
/// imported definitions keep their ordinary asset references inside a bank.
#[derive(Clone, Debug)]
pub enum AudioBankAsset<H: ControlHost> {
    Clip(AssetId, Arc<AudioClip>),
    Event(AssetId, Arc<AudioEvent>),
    SourceGraph(AssetId, Arc<AudioSourceGraphDefinition<H>>),
    Snapshot(AssetId, Arc<AudioSnapshot>),
    LanguageVariants(AssetId, Arc<AudioLanguageVariants>),
    SurfaceMaterial(AssetId, Arc<AudioSurfaceMaterial>),
}

impl<H: ControlHost> AudioBankAsset<H> {
    pub fn id(&self) -> AssetId {
        match self {
            Self::Clip(id, _)
            | Self::Event(id, _)
            | Self::SourceGraph(id, _)
            | Self::Snapshot(id, _)
            | Self::LanguageVariants(id, _)
            | Self::SurfaceMaterial(id, _) => *id,
        }
    }

    pub fn kind(&self) -> AudioBankAssetKind {
        match self {
            Self::Clip(..) => AudioBankAssetKind::Clip,
            Self::Event(..) => AudioBankAssetKind::Event,
            Self::SourceGraph(..) => AudioBankAssetKind::SourceGraph,
            Self::Snapshot(..) => AudioBankAssetKind::Snapshot,
            Self::LanguageVariants(..) => AudioBankAssetKind::LanguageVariants,
            Self::SurfaceMaterial(..) => AudioBankAssetKind::SurfaceMaterial,
        }
    }
    pub(super) fn validate(&self) -> Result<(), AudioError> {
        if self.id().value().is_nil() {
            return Err(super::invalid("bank asset identity must not be nil"));
        }
        match self {
            Self::Clip(_, clip) => acacia_audio_core::validate_clip(clip, clip.sample_rate),
            Self::Event(_, event) => event_definition(event).validate(),
            Self::SourceGraph(_, graph) => graph
                .validate_structure()
                .map(|_| ())
                .map_err(|error| AudioError::InvalidEvent(error.to_string())),
            Self::Snapshot(_, snapshot) => snapshot.validate(),
            Self::LanguageVariants(_, document) => language_variants_definition(document).validate(),
            Self::SurfaceMaterial(_, material) => surface_material_definition(material).validate(),
        }
    }

    pub(super) fn clip(&self) -> Option<&AudioClip> {
        match self {
            Self::Clip(_, clip) => Some(clip),
            _ => None,
        }
    }

    /// Handles returned to callers may be reloaded without modifying the
    /// bank's immutable version or bypassing residency admission.
    pub fn handle(&self) -> UntypedHandle {
        match self {
            Self::Clip(id, asset) => snapshot(*id, asset),
            Self::Event(id, asset) => snapshot(*id, asset),
            Self::SourceGraph(id, asset) => snapshot(*id, asset),
            Self::Snapshot(id, asset) => snapshot(*id, asset),
            Self::LanguageVariants(id, asset) => snapshot(*id, asset),
            Self::SurfaceMaterial(id, asset) => snapshot(*id, asset),
        }
    }

    pub(super) fn typed<T: Asset>(&self) -> Result<Handle<T>, AudioError> {
        self.handle()
            .typed()
            .ok_or_else(|| super::invalid("bank asset type does not match"))
    }
    pub fn same_version(&self, other: &Self) -> bool {
        if self.id() != other.id() {
            return false;
        }
        match (self, other) {
            (Self::Clip(_, left), Self::Clip(_, right)) => same_clip(left, right),
            (Self::Event(_, left), Self::Event(_, right)) => left == right,
            (Self::SourceGraph(_, left), Self::SourceGraph(_, right)) => left == right,
            (Self::Snapshot(_, left), Self::Snapshot(_, right)) => left == right,
            (Self::LanguageVariants(_, left), Self::LanguageVariants(_, right)) => left == right,
            (Self::SurfaceMaterial(_, left), Self::SurfaceMaterial(_, right)) => left == right,
            _ => false,
        }
    }
}

fn snapshot<T: Asset>(id: AssetId, asset: &Arc<T>) -> UntypedHandle {
    let handle = Handle::from_loaded(id, Arc::clone(asset));
    UntypedHandle::from_typed(&handle)
}

fn same_clip(left: &AudioClip, right: &AudioClip) -> bool {
    if left.sample_rate != right.sample_rate
        || left.channels != right.channels
        || left.frames != right.frames
        || left.duration != right.duration
        || left.load_type != right.load_type
        || !Arc::ptr_eq(
            acacia_audio_core::engine::clip_metadata(left),
            acacia_audio_core::engine::clip_metadata(right),
        )
    {
        return false;
    }
    match (clip_data(left), clip_data(right)) {
        (AudioClipData::Buffer(left), AudioClipData::Buffer(right)) => Arc::ptr_eq(left, right),
        (
            AudioClipData::Streaming {
                path: left_path,
                codec: left_codec,
                encoded: left_bytes,
            },
            AudioClipData::Streaming {
                path: right_path,
                codec: right_codec,
                encoded: right_bytes,
            },
        ) => {
            left_path == right_path
                && left_codec == right_codec
                && match (left_bytes, right_bytes) {
                    (Some(left), Some(right)) => Arc::ptr_eq(left, right),
                    (None, None) => true,
                    _ => false,
                }
        }
        _ => false,
    }
}

macro_rules! loaded_asset {
    ($asset:ty, $variant:ident) => {
        impl<H: ControlHost> TryFrom<&Handle<$asset>> for AudioBankAsset<H> {
            type Error = AudioError;

            fn try_from(handle: &Handle<$asset>) -> Result<Self, Self::Error> {
                let value = handle
                    .get()
                    .ok_or_else(|| super::invalid("bank assets must be loaded"))?;
                let asset = Self::$variant(handle.id(), value);
                asset.validate()?;
                Ok(asset)
            }
        }
    };
}

loaded_asset!(AudioClip, Clip);
loaded_asset!(AudioEvent, Event);
loaded_asset!(AudioSourceGraphDefinition<H>, SourceGraph);
loaded_asset!(AudioSnapshot, Snapshot);
loaded_asset!(AudioLanguageVariants, LanguageVariants);
loaded_asset!(AudioSurfaceMaterial, SurfaceMaterial);

impl<H: ControlHost> TryFrom<&UntypedHandle> for AudioBankAsset<H> {
    type Error = AudioError;

    fn try_from(handle: &UntypedHandle) -> Result<Self, Self::Error> {
        if let Some(handle) = handle.typed::<AudioClip>() {
            return Self::try_from(&handle);
        }
        if let Some(handle) = handle.typed::<AudioEvent>() {
            return Self::try_from(&handle);
        }
        if let Some(handle) = handle.typed::<AudioSourceGraphDefinition<H>>() {
            return Self::try_from(&handle);
        }
        if let Some(handle) = handle.typed::<AudioSnapshot>() {
            return Self::try_from(&handle);
        }
        if let Some(handle) = handle.typed::<AudioLanguageVariants>() {
            return Self::try_from(&handle);
        }
        if let Some(handle) = handle.typed::<AudioSurfaceMaterial>() {
            return Self::try_from(&handle);
        }
        Err(super::invalid("unsupported audio bank asset type"))
    }
}

#[cfg(test)]
#[path = "tests/asset.rs"]
pub(crate) mod tests;
