//! Surface identity and the resource that holds every live playback.

use std::collections::HashMap;
use std::sync::Arc;

use acacia_core::Entity;
use acacia_ecs::Resource;

use crate::session::PlaybackSession;

/// Which `<video>` element a playback belongs to, within one canvas.
///
/// An authored `id` survives document edits and hot reloads; a DOM index does
/// not -- insert a sibling above a `<video>` and the index moves under an
/// element nobody touched, so the playback follows the wrong node. Elements
/// carrying an `id` are keyed by it, and position is only the fallback for
/// elements that do not.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum ElementIdentity {
    Authored(Arc<str>),
    Position(u32),
}

/// Opaque identity of one video surface: a canvas entity plus the element.
///
/// The representation is deliberately private. Callers name a surface through
/// the constructors and compare the results; nothing outside this crate should
/// be able to synthesise one from a DOM index it happens to hold.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct VideoSurfaceId {
    entity: Entity,
    element: ElementIdentity,
}

impl VideoSurfaceId {
    /// Key by the element's authored `id`. Stable across reorder and reload.
    pub fn authored(entity: Entity, id: &str) -> Self {
        Self {
            entity,
            element: ElementIdentity::Authored(Arc::from(id)),
        }
    }

    /// Key by DOM position, for an element that carries no authored `id`.
    pub fn positional(entity: Entity, dom_index: u32) -> Self {
        Self {
            entity,
            element: ElementIdentity::Position(dom_index),
        }
    }

    /// The canvas the surface lives on.
    pub fn entity(&self) -> Entity {
        self.entity
    }

    /// Whether this identity survives a document edit. `false` means the
    /// element carries no authored `id` and is keyed by its position, so
    /// reordering the document moves the playback with the index.
    pub fn is_stable(&self) -> bool {
        matches!(self.element, ElementIdentity::Authored(_))
    }
}

/// All live playback sessions and their drainable lifecycle events.
///
/// Sessions are keyed by the surface that asked for them, which is what the
/// UI presenter has to hand. The key is the map's business rather than the
/// session's: a [`PlaybackSession`] carries no surface identity, so feeding
/// several presenters from one session later is a change to this map and to
/// nothing inside the session.
pub struct VideoState {
    pub sessions: HashMap<VideoSurfaceId, PlaybackSession>,
    pub events: crate::events::VideoEventQueue,
}

impl Resource for VideoState {}

impl VideoState {
    pub fn new() -> Self {
        Self {
            sessions: HashMap::new(),
            events: crate::events::VideoEventQueue::new(),
        }
    }
}

impl Default for VideoState {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
#[path = "tests/instance/mod.rs"]
mod tests;
