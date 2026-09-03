//! Who a handle names.
//!
//! `UiElementId` is opaque: a slot plus the mount generation of the occupant
//! that slot refers to. One mount's nodes occupy one contiguous slot range, so
//! a node's slot is its index in that range and no per-node table exists. The
//! range belongs to the canvas: a remount of the same canvas keeps it and moves
//! the generation on, so a handle from before the remount is refused as stale
//! rather than addressing whatever node now sits at that index. A handle from
//! another canvas falls outside the range and is refused as foreign.

use std::sync::atomic::{AtomicU64, Ordering};

use acacia_ui_api::{UiDocumentInstanceId, UiElementId};

use super::MountedUiInstance;

/// Why a handle names nothing on the instance it was given to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiHandleRefusal {
    /// The slot belongs to this canvas but to an earlier mount of it. The
    /// document was remounted and the element the handle named is gone.
    Stale,
    /// The slot belongs to no mount of this canvas.
    ForeignInstance,
    /// The element holds no writable text slot: it has element children or
    /// several text runs, so there is no single run a write could replace.
    NotWritableText,
    /// The identifier names no canonical longhand. Shorthands are expanded
    /// before the cascade, so they are never a runtime mutation target.
    NotALonghand,
    /// The longhand's own grammar refuses the value. A refused value is never
    /// stored, so a caller is told rather than left waiting for a change the
    /// cascade would drop.
    UnsupportedValue,
}

/// Slots handed out so far. Slot zero is never handed out: slot zero at
/// generation zero is the reserved empty identity.
static NEXT_SLOT: AtomicU64 = AtomicU64::new(1);

/// Reserve a fresh contiguous slot range for a mount of `node_count` nodes.
pub(super) fn allocate(node_count: usize) -> (u64, u64) {
    let capacity = (node_count as u64).max(1);
    (NEXT_SLOT.fetch_add(capacity, Ordering::Relaxed), capacity)
}

impl MountedUiInstance {
    /// The generation every identity this mount hands out reports.
    pub fn generation(&self) -> u32 {
        self.generation
    }

    /// Identity of this mounted document instance.
    ///
    /// The slot range is what makes one mount distinguishable from another, so
    /// it is also what names the instance: two canvases mounting the same
    /// document hold different ranges and report different instances, and a
    /// remount of one canvas keeps its range and stays the same instance while
    /// its generation moves on.
    pub fn document_instance(&self) -> UiDocumentInstanceId {
        UiDocumentInstanceId::new(self.slot_base)
    }

    /// Identity of one mounted node.
    pub fn identify(&self, node: u32) -> UiElementId {
        if u64::from(node) >= self.slot_capacity {
            return UiElementId::NONE;
        }
        UiElementId::new(self.slot_base + u64::from(node), self.generation)
    }

    /// The node `id` names here, or why it names none.
    pub fn resolve(&self, id: UiElementId) -> Result<u32, UiHandleRefusal> {
        let Some(offset) = id.slot.checked_sub(self.slot_base) else {
            return Err(UiHandleRefusal::ForeignInstance);
        };
        if offset >= self.slot_capacity {
            return Err(UiHandleRefusal::ForeignInstance);
        }
        if id.generation != self.generation {
            return Err(UiHandleRefusal::Stale);
        }
        let node = offset as u32;
        if node as usize >= self.nodes.len() {
            return Err(UiHandleRefusal::Stale);
        }
        Ok(node)
    }

    /// Identity of the element the document addresses as `authored_id`, by its
    /// `data-acacia-id` or its `id`.
    pub fn element_handle(&self, authored_id: &str) -> Option<UiElementId> {
        self.find_authored_node(authored_id)
            .map(|node| self.identify(node))
    }

    /// The node the document addresses as `authored_id`.
    pub(crate) fn find_authored_node(&self, authored_id: &str) -> Option<u32> {
        self.document
            .dom
            .nodes
            .iter()
            .position(|node| {
                node.local_id.as_deref() == Some(authored_id)
                    || node.id.as_deref() == Some(authored_id)
            })
            .map(|index| index as u32)
    }

    /// Keep the slot range of the mount this instance replaces, and report the
    /// next generation of it, so handles from the previous mount are refused as
    /// stale instead of falling outside every range.
    ///
    /// A document that outgrew the range it is replacing keeps its own fresh
    /// one: an old handle then names no live slot at all, which is refused just
    /// as firmly.
    pub(crate) fn adopt_identity_of(&mut self, previous: &MountedUiInstance) {
        if self.slot_capacity > previous.slot_capacity {
            return;
        }
        self.slot_base = previous.slot_base;
        self.slot_capacity = previous.slot_capacity;
        self.generation = previous.generation.saturating_add(1);
    }
}
