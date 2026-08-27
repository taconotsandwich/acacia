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

    /// The fixed-width value that names this surface outside the engine.
    pub fn token(&self) -> VideoSurfaceToken {
        let mut hash = FNV_OFFSET;
        hash = fnv1a(hash, &self.entity.index().to_le_bytes());
        hash = fnv1a(hash, &self.entity.generation().to_le_bytes());
        match &self.element {
            ElementIdentity::Authored(id) => {
                hash = fnv1a(hash, &[AUTHORED_TAG]);
                hash = fnv1a(hash, id.as_bytes());
            }
            ElementIdentity::Position(index) => {
                hash = fnv1a(hash, &[POSITION_TAG]);
                hash = fnv1a(hash, &index.to_le_bytes());
            }
        }
        VideoSurfaceToken(if hash == 0 { 1 } else { hash })
    }
}

/// The name one video surface answers to outside the engine.
///
/// [`VideoSurfaceId`] holds a string, and the event record that carries a
/// surface across the ABI is fixed-layout, so what crosses is a 64-bit digest
/// of the identity rather than the identity itself. Two surfaces are the same
/// surface exactly when their tokens match, and a token computed on one run
/// matches the same surface on the next, so a game may store one.
///
/// Zero is [`VideoSurfaceToken::NONE`] and never names a surface, so a zeroed
/// record reads as naming none rather than as naming the first one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct VideoSurfaceToken(u64);

impl VideoSurfaceToken {
    /// Names no surface.
    pub const NONE: Self = Self(0);

    /// The value as it crosses the ABI.
    pub fn get(self) -> u64 {
        self.0
    }
}

/// FNV-1a 64, the workspace's stable-identity digest -- see `ui_action_id`.
/// A digest rather than a counter because it has to agree across processes
/// and across runs without anything being written down.
const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x100_0000_01b3;

/// Tags keep an authored `id` from colliding with the decimal spelling of a
/// position that happens to hash the same way.
const AUTHORED_TAG: u8 = 1;
const POSITION_TAG: u8 = 2;

fn fnv1a(mut hash: u64, bytes: &[u8]) -> u64 {
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    hash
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
