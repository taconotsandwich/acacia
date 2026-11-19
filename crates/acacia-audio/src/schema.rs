//! The data contract of the event, mix, spatial, music, and delivery features.
//! Everything here parses, serializes, and validates so editors can author it.

mod conversion;
mod hdr;
mod loaders;
mod localization;
mod material;
mod midi_sampler;
mod output;
mod reflect;
mod room;
mod state_group;

pub use crate::event::{
    ChildOptions, CurveShape, DIALOGUE_WILDCARD, DialogueEntry, DialogueEvent, LayerCrossfade,
    MusicPlaylist, MusicRuleMatch, MusicSwitchContainer, MusicSync, MusicTransitionRule,
    PlaylistItem, SegmentCues, SequenceMode, SequenceSettings, Stinger, StingerTable, SwitchCase,
    SwitchContainer, TimelineTempo, VirtualBehavior, VirtualSettings,
};
pub use conversion::{
    AudioConversionProfile, AudioConversionSettings, AudioConversionTarget, CONVERSION_TARGETS,
};
pub use hdr::{HdrConfig, HdrReleaseMode};
pub use loaders::{
    AudioConversionProfileLoader, AudioLanguageVariantsLoader, AudioReflectSettingsLoader,
    AudioStateGroupLoader, AudioSurfaceMaterialLoader, MidiSamplerDocumentLoader,
};
pub use localization::{AudioLanguageVariant, AudioLanguageVariants};
pub use material::{AudioSurface, AudioSurfaceMaterial};
pub use midi_sampler::MidiSamplerDocument;
pub use output::{AmbisonicOrder, AudioObjectConfig, SecondaryOutputConfig};
pub use reflect::{AudioReflectSettings, MultiPositionEmitter, MultiPositionMode};
pub use room::{AudioDiffractionSettings, AudioPortal, AudioRoom};
pub use state_group::{AudioStateEntry, AudioStateGroup, AudioStateTransition};

fn invalid(message: impl Into<String>) -> crate::AudioError {
    crate::AudioError::InvalidEvent(message.into())
}

fn non_empty(field: &str, value: &str) -> Result<(), crate::AudioError> {
    if value.is_empty() {
        return Err(invalid(format!("{field}: must not be empty")));
    }
    Ok(())
}

fn unit_range(field: &str, value: f32) -> Result<(), crate::AudioError> {
    if !(0.0..=1.0).contains(&value) {
        return Err(invalid(format!("{field}: {value} must be between 0 and 1")));
    }
    Ok(())
}
