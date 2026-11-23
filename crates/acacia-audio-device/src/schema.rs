//! The data contract of the event, mix, spatial, music, and delivery features.
//! Everything here parses, serializes, and validates so editors can author it.

pub use crate::{
    event::ChildOptions, event::DIALOGUE_WILDCARD, event::DialogueEntry, event::DialogueEvent,
    event::LayerCrossfade, event::MusicPlaylist, event::MusicRuleMatch,
    event::MusicSwitchContainer, event::MusicSync, event::MusicTransitionRule, event::PlaylistItem,
    event::SegmentCues, event::SequenceMode, event::SequenceSettings, event::Stinger,
    event::StingerTable, event::SwitchCase, event::SwitchContainer, event::TimelineTempo,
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

pub mod conversion;

pub mod loaders;

pub mod localization;

pub mod midi_sampler;

pub mod state_group;
