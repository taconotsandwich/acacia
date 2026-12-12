//! What a mounted instance holds for each collection its document projects.
//!
//! A collection is a list of records with stable keys. The store here is the
//! whole of that: an ordered list per collection, plus the copies of the item
//! template each record is currently projected through. Nothing here decides
//! whether a change is allowed -- that is checked before any of it is applied,
//! so a store that exists is a store that agrees with the tree beside it.

use super::compiled::UiCollectionView;
use acacia_ui_api::{UiCollectionFieldId, UiCollectionId};

use super::{MountedUiInstance, UiSelectionKey};
use crate::presentation::UiBindingValue;

/// One record of a collection.
///
/// The key is carried beside the fields rather than being one of them, so a
/// record's identity never depends on a value a caller may rewrite.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct UiCollectionRecord {
    /// What names this record, for as long as it is in the collection.
    pub key: UiSelectionKey,
    /// The parent record in a hierarchy; absent records are roots.
    pub parent: Option<UiSelectionKey>,
    /// The fields the templates read, by the identity each name derives.
    pub fields: Vec<(UiCollectionFieldId, UiBindingValue)>,
}

impl UiCollectionRecord {
    /// A record with a key and fields.
    pub fn new(key: UiSelectionKey, fields: Vec<(UiCollectionFieldId, UiBindingValue)>) -> Self {
        Self {
            key,
            parent: None,
            fields,
        }
    }

    /// Place this record under another record with the given full typed key.
    pub fn with_parent(mut self, parent: UiSelectionKey) -> Self {
        self.parent = Some(parent);
        self
    }

    /// What this record holds for `field`.
    pub fn field(&self, field: UiCollectionFieldId) -> Option<&UiBindingValue> {
        self.fields
            .iter()
            .find(|(known, _)| *known == field)
            .map(|(_, value)| value)
    }
}

/// One change to one collection.
///
/// A diff is a batch of these. The batch is checked as a whole against what
/// the collection holds, and only then applied, so a change that names a
/// record the batch removed earlier is refused rather than half-applied.
#[derive(Clone, Debug, PartialEq)]
pub enum UiCollectionChange {
    /// Insert a new record after `after`, or at the start when it names none.
    Insert {
        /// The sibling to insert after.
        after: Option<UiSelectionKey>,
        /// The record to insert.
        record: UiCollectionRecord,
    },
    /// Replace some fields of an existing record. Fields it does not name keep
    /// what they held.
    Update {
        /// The record to update.
        key: UiSelectionKey,
        /// The field values to write.
        fields: Vec<(UiCollectionFieldId, UiBindingValue)>,
    },
    /// Move an existing record after `after`, or to the start.
    Move {
        /// The record to move.
        key: UiSelectionKey,
        /// The sibling to move it after.
        after: Option<UiSelectionKey>,
    },
    /// Remove an existing record.
    Remove {
        /// The record to remove.
        key: UiSelectionKey,
    },
    /// Remove every record.
    Clear,
}

/// One collection's records and the copies projecting them.
#[derive(Clone, Debug, Default)]
pub struct UiCollectionState {
    /// The records, in the order they are projected.
    pub records: Vec<UiCollectionRecord>,
}

/// An opaque, detached copy of an item template parked in a collection view's pool.
///
/// External callers cannot construct, inspect, or mutate a parked copy; only
/// `mounted` may release an attached item into one or reattach it through
/// [`super::LiveNode`].
///
/// ```compile_fail
/// use acacia_ui_mount::mounted::collection::PooledCopy;
///
/// let _ = PooledCopy {
///     mount: 0,
///     view: 0,
///     template: 0,
///     root: 0,
///     length: 0,
///     generation: 0,
///     scaffold_epoch: 0,
///     hints: Vec::new(),
/// };
/// ```
///
/// ```compile_fail
/// use acacia_ui_mount::mounted::collection::PooledCopy;
///
/// fn duplicate(copy: &PooledCopy) -> PooledCopy {
///     copy.clone()
/// }
/// ```
#[derive(Debug)]
pub struct PooledCopy {
    pub(super) mount: u64,
    pub(super) view: usize,
    pub(super) template: u32,
    pub(super) root: u32,
    pub(super) length: u32,
    pub(super) generation: u32,
    pub(super) scaffold_epoch: u64,
    pub(super) hints: Vec<(u32, u32)>,
    pub(super) default_summaries: Vec<(u32, u32)>,
}

/// One copy of an item template, attached and live.
#[derive(Debug)]
pub(crate) struct ProjectedItem {
    pub(crate) generation: u32,
    /// The first node index of the copy, which is its root.
    pub(crate) root: u32,
    /// How many nodes the copy holds, so the copy's node `n` of the template
    /// is `root + n`.
    pub(crate) length: u32,
    /// What each of the template's bindings last wrote through this copy, in
    /// the template's binding order. A copy taken for another record has to
    /// know what the previous one left on it: a bound class is worn until the
    /// binding that put it there takes it off.
    pub(crate) bound: Vec<Option<UiBindingValue>>,
}

impl ProjectedItem {
    /// Whether `node` is one of this copy's nodes.
    pub(crate) fn holds(&self, node: u32) -> bool {
        node >= self.root && node - self.root < self.length
    }
}

/// The copies one view projects through, and which record holds each.
#[derive(Debug, Default)]
pub(crate) struct UiProjection {
    pub(crate) expanded: Vec<UiSelectionKey>,
    pub(crate) sort: Option<(acacia_ui_api::UiCollectionFieldId, bool)>,
    pub(crate) table_width: f32,
    pub(crate) selection_anchor: Option<UiSelectionKey>,
    pub(crate) rows: super::virtual_list::VirtualRows,
    /// Attached copies in projected order, each paired with its record key.
    pub(crate) mounted: Vec<(UiSelectionKey, ProjectedItem)>,
    /// Detached copies parked for reuse by this view's template.
    pool: Vec<PooledCopy>,
}

impl UiProjection {
    /// Position of `key` in [`Self::mounted`], when it is projected.
    pub(crate) fn item_of(&self, key: &UiSelectionKey) -> Option<usize> {
        self.mounted.iter().position(|(known, _)| known == key)
    }

    pub(super) fn push_pooled(&mut self, copy: PooledCopy) {
        self.pool.push(copy);
    }

    pub(super) fn pop_pooled(&mut self) -> Option<PooledCopy> {
        self.pool.pop()
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn total_copies(&self) -> usize {
        self.mounted.len() + self.pool.len()
    }
}

/// Every collection a mounted instance holds, and every view projecting one.
///
/// The tables are sized from the document at mount, so a collection the
/// document does not project is not here and a write naming it is refused for
/// naming nothing rather than quietly stored.
#[derive(Debug, Default)]
pub struct UiCollections {
    /// One entry per collection the document projects, in document order.
    collections: Vec<(UiCollectionId, UiCollectionState)>,
    /// One entry per collection view, parallel to the document's view table.
    projections: Vec<UiProjection>,
}

impl UiCollections {
    /// The store a mount of `document` starts with: every collection it
    /// projects, holding nothing.
    pub fn of(views: &[UiCollectionView]) -> Self {
        let mut collections: Vec<(UiCollectionId, UiCollectionState)> = Vec::new();
        for view in views {
            if !collections.iter().any(|(id, _)| *id == view.collection) {
                collections.push((view.collection, UiCollectionState::default()));
            }
        }
        Self {
            collections,
            projections: (0..views.len()).map(|_| UiProjection::default()).collect(),
        }
    }

    /// What the collection `id` holds, when the document projects it.
    pub fn get(&self, id: UiCollectionId) -> Option<&UiCollectionState> {
        self.collections
            .iter()
            .find(|(known, _)| *known == id)
            .map(|(_, state)| state)
    }

    /// What the collection `id` holds, to write.
    pub fn get_mut(&mut self, id: UiCollectionId) -> Option<&mut UiCollectionState> {
        self.collections
            .iter_mut()
            .find(|(known, _)| *known == id)
            .map(|(_, state)| state)
    }

    /// The copies this view projects through.
    pub(crate) fn projection_mut(&mut self, view: usize) -> Option<&mut UiProjection> {
        self.projections.get_mut(view)
    }

    /// The copies the view at `view` projects through.
    pub(crate) fn projection(&self, view: usize) -> Option<&UiProjection> {
        self.projections.get(view)
    }
}

impl MountedUiInstance {
    /// What the collection `collection` holds, in projected order, or `None`
    /// when this document projects no such collection.
    pub fn collection_records(&self, collection: UiCollectionId) -> Option<&[UiCollectionRecord]> {
        self.collections.get(collection).map(|state| state.records.as_slice())
    }

    /// The range-selection anchor stored for the collection view at `view`, when set.
    pub fn selection_anchor(&self, view: usize) -> Option<&UiSelectionKey> {
        self.collections.projection(view)?.selection_anchor.as_ref()
    }

    /// Set or clear the range-selection anchor stored for the collection view at `view`.
    pub fn set_selection_anchor(&mut self, view: usize, key: Option<UiSelectionKey>) {
        if let Some(projection) = self.collections.projection_mut(view) {
            projection.selection_anchor = key;
        }
    }

    /// Store `records` as what `collection` holds, reporting whether that
    /// changed what it held.
    pub(crate) fn write_collection_records(
        &mut self,
        collection: UiCollectionId,
        records: Vec<UiCollectionRecord>,
    ) -> bool {
        let Some(state) = self.collections.get_mut(collection) else {
            return false;
        };
        if state.records == records {
            return false;
        }
        state.records = records;
        true
    }
}
