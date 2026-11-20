pub(crate) use acacia_audio_core::validation::nested_field;
pub use acacia_audio_mixer::event::AudioEventId;
pub mod automation;

pub mod child_options;

pub mod command;

pub mod definition;

pub mod dialogue;

pub mod instrument;

pub mod layer_crossfade;

pub mod music_switch;

pub mod notices;

pub mod parameter;

pub mod parameter_value;

pub mod playlist;

pub mod sequence;

pub mod stinger;

pub mod switch;

pub mod tempo;

pub mod timeline;

pub mod transition;

pub mod concurrency;

pub mod ducking;

pub mod reference;

pub mod selection;
pub mod time_stretch;

pub use ducking::{ConcurrencyDucking, DuckingMode};

pub use acacia_audio_mixer::event::transition_status::{TransitionPhase, TransitionStatus};

pub use notices::AudioNotice;

pub use automation::{Automation, AutomationTarget, MASTER_BUS};

pub use child_options::ChildOptions;

pub use command::EventCommand;

pub use concurrency::{
    ConcurrencyDecision, ConcurrencyDecisionKind, ConcurrencyDiagnostics, ConcurrencyOptions,
    ConcurrencyPlayback, ConcurrencyReason, ConcurrencyRule, ConcurrencyScope, ConcurrencySettings,
};

pub use acacia_audio_dsp::CurveShape;

pub use definition::{AudioEventDefinition, AudioEventLoader, StealingMode};

pub use dialogue::{DIALOGUE_WILDCARD, DialogueEntry, DialogueEvent};

pub use instrument::{EventLayer, Instrument, SelectionMode};

pub use layer_crossfade::LayerCrossfade;

pub use music_switch::{MusicRuleMatch, MusicSwitchContainer, MusicTransitionRule};

pub use parameter::{BuiltinParameter, ParameterDefinition, ParameterFlags, ParameterKind};

pub use playlist::{MusicPlaylist, PlaylistItem};

pub use reference::MAX_EVENT_NESTING;

pub use sequence::{SequenceMode, SequenceSettings};

pub use acacia_audio_mixer::event::snapshot::{
    ActiveSnapshot, AudioSnapshotLoader, BlendedMix, BusVolumeMix, EffectParamMix, SnapshotData,
    blend,
};

pub use stinger::{MusicSync, Stinger, StingerTable};

pub use switch::{SwitchCase, SwitchContainer};

pub use tempo::{SegmentCues, TimelineTempo};

pub use timeline::{Marker, Region, Timeline, TimelineAction};

pub use transition::{
    EventTransition, TransitionCondition, TransitionDestination, TransitionLatePolicy,
};

pub use acacia_audio_mixer::event::virtual_behavior::{VirtualBehavior, VirtualSettings};
