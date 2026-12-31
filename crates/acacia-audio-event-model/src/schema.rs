//! The data contract of the event, mix, spatial, music, and delivery features.
//! Everything here parses, serializes, and validates so editors can author it.

pub use crate::{
    ChildOptions, DIALOGUE_WILDCARD, DialogueEntry, DialogueEvent, LayerCrossfade, MusicPlaylist, MusicRuleMatch,
    MusicSwitchContainer, MusicSync, MusicTransitionRule, PlaylistItem, SegmentCues, SequenceMode, SequenceSettings,
    Stinger, StingerTable, SwitchCase, SwitchContainer, TimelineTempo,
};

pub use conversion::{AudioConversionProfile, AudioConversionSettings, AudioConversionTarget, CONVERSION_TARGETS};
pub use loaders::{
    AudioConversionProfileLoader, AudioLanguageVariantsLoader, AudioReflectSettingsLoader, AudioStateGroupLoader,
    AudioSurfaceMaterialLoader, MidiSamplerDocumentLoader,
};
pub use localization::{AudioLanguageVariant, AudioLanguageVariants, AudioLanguageVariantsDefinition};
pub use midi_sampler::MidiSamplerDocument;
pub use state_group::{AudioStateEntry, AudioStateGroup, AudioStateTransition};

pub mod conversion;

pub mod loaders;

pub mod localization;

pub mod midi_sampler;

pub mod state_group;

#[cfg(test)]
#[path = "tests/schema.rs"]
pub(crate) mod tests;
