//! Internal building block of `acacia-audio`; not a stable API.
//! Games use the `acacia-audio` facade.
//!
//! The authored audio model: event definitions, their instruments, music
//! containers and timelines, and the `schema` documents editors author.

#[cfg(feature = "test-support")]
macro_rules! test_access {
 ($(#[$attr:meta])* $vis:vis $kind:ident $($rest:tt)*) => {$(#[$attr])* pub $kind $($rest)*};
}
#[cfg(not(feature = "test-support"))]
macro_rules! test_access {
 ($(#[$attr:meta])* $vis:vis $kind:ident $($rest:tt)*) => {$(#[$attr])* $vis $kind $($rest)*};
}

pub mod automation;
pub mod child_options;
pub mod command;
pub mod definition;
pub mod dialogue;
pub mod instrument;
pub mod layer_crossfade;
pub mod music_switch;
pub mod parameter_value;
pub mod playlist;
pub mod reference;
pub mod schema;
pub mod selection;
pub mod sequence;
pub mod stinger;
pub mod switch;
pub mod tempo;
pub mod time_stretch;
pub mod timeline;
pub mod transition;

pub use child_options::ChildOptions;
pub use command::EventCommand;
pub use definition::{AudioEventDefinition, AudioEventLoader, StealingMode};
pub use dialogue::{DIALOGUE_WILDCARD, DialogueEntry, DialogueEvent};
pub use instrument::{EventLayer, Instrument, SelectionMode};
pub use layer_crossfade::LayerCrossfade;
pub use music_switch::{MusicRuleMatch, MusicSwitchContainer, MusicTransitionRule};
pub use playlist::{MusicPlaylist, PlaylistItem};
pub use reference::MAX_EVENT_NESTING;
pub use sequence::{SequenceMode, SequenceSettings};
pub use stinger::{MusicSync, Stinger, StingerTable};
pub use switch::{SwitchCase, SwitchContainer};
pub use tempo::{SegmentCues, TimelineTempo};
pub use timeline::{Marker, Region, Timeline, TimelineAction};
pub use transition::{EventTransition, TransitionCondition, TransitionDestination};
