//! Who a handle names.
//!
//! `UIElementId` is opaque: a slot plus the mount generation of the occupant
//! that slot refers to. One mount's nodes occupy one contiguous slot range, so
//! a node's slot is its index in that range and no per-node table exists. The
//! range belongs to the canvas: a remount of the same canvas keeps it and moves
//! the generation on, so a handle from before the remount is refused as stale
//! rather than addressing whatever node now sits at that index. A handle from
//! another canvas falls outside the range and is refused as foreign.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::atomic::{AtomicU64, Ordering};

use acacia_ui_api::{UIDocumentInstanceId, UIElementId};

use super::MountedUIInstance;

/// Why a handle names nothing on the instance it was given to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UIHandleRefusal {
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

/// One further slot range, for nodes a projection added after the mount.
///
/// The mount's own range is sized to the document, and a projected record is
/// not in the document. A second range is reserved rather than the first one
/// re-based, because re-basing would move every handle already handed out.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SlotSegment {
    /// The first node index this range answers for.
    first_node: u32,
    /// The first slot of the range.
    base: u64,
    /// How many nodes it answers for.
    capacity: u64,
}

impl MountedUIInstance {
    /// The document's mount generation. Recycled items carry later generations.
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
    pub fn document_instance(&self) -> UIDocumentInstanceId {
        UIDocumentInstanceId::new(self.slot_base)
    }

    /// Identity of one mounted node.
    pub fn identify(&self, node: u32) -> UIElementId {
        let owner_or_node = self
            .nodes
            .get(node as usize)
            .and_then(|entry| {
                entry
                    .tooltip_owner
                    .or(entry.default_summary_owner)
                    .or(entry.prompt_image_owner)
                    .or_else(|| {
                        entry
                            .in_picker
                            .then(|| self.input_picker.as_ref().and_then(|picker| picker.owner()))
                            .flatten()
                    })
            })
            .unwrap_or(node);
        let generation = if (owner_or_node as usize) < self.authored_children.len() {
            self.generation
        } else if let Some((view, item)) = self.projected_item(owner_or_node) {
            self.collections.projection(view).expect("projected view").mounted[item]
                .1
                .generation
        } else {
            return UIElementId::NONE;
        };
        match self.slot_of(node) {
            Some(slot) => UIElementId::new(slot, generation),
            None => UIElementId::NONE,
        }
    }

    /// The slot `node` occupies, over the mount's range and every range a
    /// projection added since.
    fn slot_of(&self, node: u32) -> Option<u64> {
        if u64::from(node) < self.slot_capacity {
            return Some(self.slot_base + u64::from(node));
        }
        let at = self.slot_extra.partition_point(|segment| segment.first_node <= node);
        let segment = self.slot_extra.get(at.checked_sub(1)?)?;
        (u64::from(node - segment.first_node) < segment.capacity)
            .then(|| segment.base + u64::from(node - segment.first_node))
    }

    /// The node `id` names here, or why it names none.
    pub fn resolve(&self, id: UIElementId) -> Result<u32, UIHandleRefusal> {
        let node = self.node_of(id).ok_or(UIHandleRefusal::ForeignInstance)?;
        if self.identify(node) != id {
            return Err(UIHandleRefusal::Stale);
        }
        if node as usize >= self.nodes.len() {
            return Err(UIHandleRefusal::Stale);
        }
        Ok(node)
    }

    /// The node index `id`'s slot falls on, whichever range holds it.
    fn node_of(&self, id: UIElementId) -> Option<u32> {
        if let Some(offset) = id.slot.checked_sub(self.slot_base)
            && offset < self.slot_capacity
        {
            return Some(offset as u32);
        }
        let at = self.slot_extra.partition_point(|segment| segment.base <= id.slot);
        let segment = self.slot_extra.get(at.checked_sub(1)?)?;
        let offset = id.slot - segment.base;
        (offset < segment.capacity).then(|| segment.first_node + offset as u32)
    }

    /// Every slot range a handle on this mount can fall in: its own, then the
    /// ones projections took. Slots are handed out in ascending order and a
    /// projection's range is taken after the mount's, so these ascend too.
    pub fn slot_ranges(&self) -> impl Iterator<Item = Range<u64>> + '_ {
        let own = self.slot_base..self.slot_base + self.slot_capacity;
        core::iter::once(own).chain(
            self.slot_extra
                .iter()
                .map(|segment| segment.base..segment.base + segment.capacity),
        )
    }

    /// Reserve slots for every node index up to `node_count`.
    ///
    /// A projection appends nodes to a mount that was sized for the document,
    /// so the mount takes a further range for them. Ranges are never handed
    /// back. Recycled copies reuse slots with a new generation, so old handles
    /// cannot address the next record occupying them.
    ///
    /// Rows are added one copy at a time, so the last range grows in place
    /// while no other mount has taken the slots after it. Once one has, the
    /// next range is taken at least as large as every range before it, so a
    /// mount holds few ranges however its growth interleaves with others'.
    pub(crate) fn reserve_slots(&mut self, node_count: usize) {
        self.style_dirty_stack
            .reserve(node_count.saturating_sub(self.style_dirty_stack.len()));
        self.placements.reserve(node_count);
        let covered = self.slot_extra.last().map_or(self.slot_capacity, |segment| {
            u64::from(segment.first_node) + segment.capacity
        });
        let node_count = node_count as u64;
        if node_count <= covered {
            return;
        }
        let needed = node_count - covered;
        if let Some(last) = self.slot_extra.last_mut() {
            let end = last.base + last.capacity;
            if NEXT_SLOT
                .compare_exchange(end, end + needed, Ordering::Relaxed, Ordering::Relaxed)
                .is_ok()
            {
                last.capacity += needed;
                return;
            }
        }
        let capacity = needed.max(covered - self.slot_capacity);
        let base = NEXT_SLOT.fetch_add(capacity, Ordering::Relaxed);
        self.slot_extra.push(SlotSegment {
            first_node: covered as u32,
            base,
            capacity,
        });
    }

    /// Identity of the element the document addresses as `authored_id`, by its
    /// `acacia-id` or its `id`.
    pub fn element_handle(&self, authored_id: &str) -> Option<UIElementId> {
        self.find_authored_node(authored_id).map(|node| self.identify(node))
    }

    /// Address a template-local element within one keyed record of a view.
    pub fn collection_item_handle(
        &self,
        view: UIElementId,
        key: &super::UISelectionKey,
        authored_id: &str,
    ) -> Option<UIElementId> {
        let element = self.resolve(view).ok()?;
        let element = crate::systems::controls::select::popup(self.view(), element).unwrap_or(element);
        let index = self.collection_views.iter().position(|view| view.element == element)?;
        let projection = self.collections.projection(index)?;
        let item = &projection.mounted[projection.item_of(key)?].1;
        (item.root..item.root + item.length)
            .find(|&node| {
                let node = &self.dom.nodes[node as usize];
                node.local_id.as_deref() == Some(authored_id) || node.id.as_deref() == Some(authored_id)
            })
            .map(|node| self.identify(node))
    }

    /// The node the document addresses as `authored_id`.
    pub fn find_authored_node(&self, authored_id: &str) -> Option<u32> {
        self.dom.nodes[..self.authored_children.len()]
            .iter()
            .position(|node| node.local_id.as_deref() == Some(authored_id) || node.id.as_deref() == Some(authored_id))
            .map(|index| index as u32)
    }

    /// Every authored id the document addresses, with the handle
    /// [`Self::element_handle`] answers for it.
    ///
    /// The first node naming an id wins, by its `acacia-id` or its `id`,
    /// exactly as a lookup finds it.
    pub fn authored_handles(&self) -> HashMap<String, UIElementId> {
        let mut handles = HashMap::new();
        for (index, node) in self.dom.nodes[..self.authored_children.len()].iter().enumerate() {
            for name in [&node.local_id, &node.id].into_iter().flatten() {
                if !handles.contains_key(name.as_str()) {
                    handles.insert(name.clone(), self.identify(index as u32));
                }
            }
        }
        handles
    }

    pub(crate) fn find_local_node(&self, origin: u32, authored_id: &str) -> Option<u32> {
        if let Some((view, item)) = self.projected_item(origin) {
            let item = &self.collections.projection(view)?.mounted[item].1;
            return (item.root..item.root + item.length).find(|&node| {
                let node = &self.dom.nodes[node as usize];
                node.local_id.as_deref() == Some(authored_id) || node.id.as_deref() == Some(authored_id)
            });
        }
        self.find_authored_node(authored_id)
    }

    /// Keep the slot range of the mount this instance replaces, and report the
    /// next generation of it, so handles from the previous mount are refused as
    /// stale instead of falling outside every range.
    ///
    /// A document that outgrew the range it is replacing keeps its own fresh
    /// one: an old handle then names no live slot at all, which is refused just
    /// as firmly.
    pub(crate) fn adopt_identity_of(&mut self, previous: &MountedUIInstance) {
        if self.slot_capacity > previous.slot_capacity {
            return;
        }
        self.slot_base = previous.slot_base;
        self.slot_capacity = previous.slot_capacity;
        self.slot_extra.clear();
        let next = previous
            .generation
            .max(previous.max_generation)
            .checked_add(1)
            .expect("UI identity generation exhausted");
        self.generation = next;
        self.max_generation = next;
    }
}
