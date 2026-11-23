use serde::{Deserialize, Serialize};

use super::{ChildOptions, SelectionMode, StingerTable};
use acacia_audio_core::AudioError;

const MAX_DEPTH: usize = 16;
const MAX_ITEMS: usize = 4096;

/// A node of a music playlist. Weights apply when the parent group picks at
/// random, and loop counts of zero repeat until stopped.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PlaylistItem {
    Segment {
        event: String,
        #[serde(default = "one")]
        loop_count: u32,
        #[serde(default = "unity")]
        weight: f32,
    },
    Group {
        selection: SelectionMode,
        children: Vec<PlaylistItem>,
        #[serde(default = "one")]
        loop_count: u32,
        #[serde(default = "unity")]
        weight: f32,
    },
}

fn one() -> u32 {
    1
}

fn unity() -> f32 {
    1.0
}

impl PlaylistItem {
    fn collect<'a>(&'a self, references: &mut Vec<&'a str>) {
        match self {
            Self::Segment { event, .. } => references.push(event),
            Self::Group { children, .. } => {
                for child in children {
                    child.collect(references);
                }
            }
        }
    }

    fn collect_mut<'a>(&'a mut self, references: &mut Vec<&'a mut String>) {
        match self {
            Self::Segment { event, .. } => references.push(event),
            Self::Group { children, .. } => {
                for child in children {
                    child.collect_mut(references);
                }
            }
        }
    }
    test_access! {

        fn validate(&self, depth: usize, items: &mut usize) -> Result<(), AudioError> {
            *items += 1;
            if depth > MAX_DEPTH || *items > MAX_ITEMS {
                return Err(AudioError::InvalidEvent(format!(
                    "root: playlists hold at most {MAX_ITEMS} items, {MAX_DEPTH} levels deep"
                )));
            }
            let weight = match self {
                Self::Segment { event, weight, .. } => {
                    if event.is_empty() {
                        return Err(AudioError::InvalidEvent(
                            "root: segment event must not be empty".into(),
                        ));
                    }
                    weight
                }
                Self::Group {
                    children, weight, ..
                } => {
                    if children.is_empty() {
                        return Err(AudioError::InvalidEvent(
                            "root: group must hold at least one child".into(),
                        ));
                    }
                    for child in children {
                        child.validate(depth + 1, items)?;
                    }
                    weight
                }
            };
            if !(weight.is_finite() && *weight > 0.0) {
                return Err(AudioError::InvalidEvent(
                    "root: weight must be finite and positive".into(),
                ));
            }
            Ok(())
        }
    }
}

/// A tree of segments and groups played in a deterministic order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MusicPlaylist {
    pub root: PlaylistItem,
    #[serde(default, skip_serializing_if = "StingerTable::is_empty")]
    pub stingers: StingerTable,
    #[serde(default, skip_serializing_if = "ChildOptions::is_default")]
    pub child: ChildOptions,
}

impl MusicPlaylist {
    pub(super) fn references(&self) -> Vec<&str> {
        let mut references = self.segments();
        references.extend(self.stingers.references());
        references
    }

    /// The events it starts with its child options: every segment, in order.
    pub(super) fn segments(&self) -> Vec<&str> {
        let mut segments = Vec::new();
        self.root.collect(&mut segments);
        segments
    }

    pub(super) fn references_mut(&mut self) -> Vec<&mut String> {
        let mut references = Vec::new();
        self.root.collect_mut(&mut references);
        references.extend(self.stingers.references_mut());
        references
    }
    test_access! {

        pub(super) fn validate(&self) -> Result<(), AudioError> {
            self.root.validate(1, &mut 0)?;
            acacia_audio_core::validation::nested_field("stingers", self.stingers.validate())?;
            acacia_audio_core::validation::nested_field("child", self.child.validate())
        }
    }
}
