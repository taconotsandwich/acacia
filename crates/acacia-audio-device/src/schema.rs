//! The data contract of the event, mix, spatial, music, and delivery features.
//! Everything here parses, serializes, and validates so editors can author it.

pub use crate::event::{
    ChildOptions, CurveShape, DIALOGUE_WILDCARD, DialogueEntry, DialogueEvent, LayerCrossfade,
    MusicPlaylist, MusicRuleMatch, MusicSwitchContainer, MusicSync, MusicTransitionRule,
    PlaylistItem, SegmentCues, SequenceMode, SequenceSettings, Stinger, StingerTable, SwitchCase,
    SwitchContainer, TimelineTempo, VirtualBehavior, VirtualSettings,
};
pub use acacia_audio_dsp::schema::{AudioDiffractionSettings, AudioPortal, AudioRoom};
pub use acacia_audio_dsp::schema::{AudioReflectSettings, MultiPositionEmitter, MultiPositionMode};
pub use acacia_audio_dsp::schema::{AudioSurface, AudioSurfaceMaterial};
pub use acacia_audio_mixer::schema::hdr::{HdrConfig, HdrReleaseMode};
pub use acacia_audio_mixer::schema::output::{
    AmbisonicOrder, AudioObjectConfig, SecondaryOutputConfig,
};
pub use conversion::{
    AudioConversionProfile, AudioConversionSettings, AudioConversionTarget, CONVERSION_TARGETS,
};
pub use loaders::{
    AudioConversionProfileLoader, AudioLanguageVariantsLoader, AudioReflectSettingsLoader,
    AudioStateGroupLoader, AudioSurfaceMaterialLoader, MidiSamplerDocumentLoader,
};
pub use localization::{AudioLanguageVariant, AudioLanguageVariants};
pub use midi_sampler::MidiSamplerDocument;
pub use state_group::{AudioStateEntry, AudioStateGroup, AudioStateTransition};

pub(crate) use acacia_audio_core::validation::{invalid, non_empty, unit_range};

pub mod conversion;

pub mod loaders;

pub mod localization;

pub mod midi_sampler;

pub mod state_group;
