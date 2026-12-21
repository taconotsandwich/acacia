//! What a mounted instance holds for each collection its document projects.
//!
//! A collection is a list of records with stable keys. Each visible record is
//! materialized as a live ECS element/text subtree under its collection view
//! entity and despawned when the record leaves the mounted window.

use acacia_core::Entity;
use acacia_ui_api::{UICollectionFieldId, UICollectionId};

use super::compiled::UICollectionView;
use super::{MountedUIInstance, UISelectionKey};
use crate::presentation::UIBindingValue;

/// One record of a collection.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct UICollectionRecord {
    /// What names this record, for as long as it is in the collection.
    pub key: UISelectionKey,
    /// The parent record in a hierarchy; absent records are roots.
    pub parent: Option<UISelectionKey>,
    /// The fields the templates read, by the identity each name derives.
    pub fields: Vec<(UICollectionFieldId, UIBindingValue)>,
}

impl UICollectionRecord {
    /// A record with a key and fields.
    pub fn new(key: UISelectionKey, fields: Vec<(UICollectionFieldId, UIBindingValue)>) -> Self {
        Self {
            key,
            parent: None,
            fields,
        }
    }

    /// Place this record under another record with the given full typed key.
    pub fn with_parent(mut self, parent: UISelectionKey) -> Self {
        self.parent = Some(parent);
        self
    }

    /// What this record holds for `field`.
    pub fn field(&self, field: UICollectionFieldId) -> Option<&UIBindingValue> {
        self.fields
            .iter()
            .find(|(known, _)| *known == field)
            .map(|(_, value)| value)
    }
}

/// One change to one collection.
#[derive(Clone, Debug, PartialEq)]
pub enum UICollectionChange {
    /// Insert a new record after `after`, or at the start when it names none.
    Insert {
        after: Option<UISelectionKey>,
        record: UICollectionRecord,
    },
    /// Replace some fields of an existing record.
    Update {
        key: UISelectionKey,
        fields: Vec<(UICollectionFieldId, UIBindingValue)>,
    },
    /// Move an existing record after `after`, or to the start.
    Move {
        key: UISelectionKey,
        after: Option<UISelectionKey>,
    },
    /// Remove an existing record.
    Remove { key: UISelectionKey },
    /// Remove every record.
    Clear,
}

/// One collection's records.
#[derive(Clone, Debug, Default)]
pub struct UICollectionState {
    /// The records, in the order they are projected.
    pub records: Vec<UICollectionRecord>,
}

/// One materialized ECS subtree of an item template, attached and live.
#[derive(Debug)]
pub(crate) struct ProjectedItem {
    /// The root entity of this item subtree.
    pub(crate) root: Entity,
    /// Every spawned ECS entity in this item subtree, indexed by template node
    /// offset (`nodes[0]` is `root`).
    pub(crate) nodes: Vec<Entity>,
    /// What each of the template's bindings last wrote through this item, in
    /// the template's binding order.
    pub(crate) bound: Vec<Option<UIBindingValue>>,
}

impl ProjectedItem {
    /// Whether `entity` is one of this item's spawned entities.
    pub(crate) fn holds(&self, entity: Entity) -> bool {
        self.nodes.contains(&entity)
    }

    /// Template offset of `entity` within this item, if it belongs to it.
    pub(crate) fn offset_of(&self, entity: Entity) -> Option<u32> {
        self.nodes
            .iter()
            .position(|&known| known == entity)
            .map(|pos| pos as u32)
    }
}

/// The projected items one view holds, and which record owns each.
#[derive(Debug, Default)]
pub(crate) struct UIProjection {
    pub(crate) expanded: Vec<UISelectionKey>,
    pub(crate) sort: Option<(acacia_ui_api::UICollectionFieldId, bool)>,
    pub(crate) table_width: f32,
    pub(crate) selection_anchor: Option<UISelectionKey>,
    pub(crate) rows: super::virtual_list::VirtualRows,
    /// Attached ECS item subtrees in projected order, paired with record key.
    pub(crate) mounted: Vec<(UISelectionKey, ProjectedItem)>,
}

impl UIProjection {
    /// Position of `key` in [`Self::mounted`], when it is projected.
    pub(crate) fn item_of(&self, key: &UISelectionKey) -> Option<usize> {
        self.mounted.iter().position(|(known, _)| known == key)
    }
}

/// Every collection a mounted instance holds, and every view projecting one.
#[derive(Debug, Default)]
pub struct UICollections {
    /// One entry per collection the document projects, in document order.
    collections: Vec<(UICollectionId, UICollectionState)>,
    /// One entry per collection view, parallel to the document's view table.
    projections: Vec<UIProjection>,
}

impl UICollections {
    /// The store a mount of `document` starts with: every collection it
    /// projects, holding nothing.
    pub fn of(views: &[UICollectionView]) -> Self {
        let mut collections: Vec<(UICollectionId, UICollectionState)> = Vec::new();
        for view in views {
            if !collections.iter().any(|(id, _)| *id == view.collection) {
                collections.push((view.collection, UICollectionState::default()));
            }
        }
        Self {
            collections,
            projections: (0..views.len()).map(|_| UIProjection::default()).collect(),
        }
    }

    /// What the collection `id` holds, when the document projects it.
    pub fn get(&self, id: UICollectionId) -> Option<&UICollectionState> {
        self.collections
            .iter()
            .find(|(known, _)| *known == id)
            .map(|(_, state)| state)
    }

    /// What the collection `id` holds, to write.
    pub fn get_mut(&mut self, id: UICollectionId) -> Option<&mut UICollectionState> {
        self.collections
            .iter_mut()
            .find(|(known, _)| *known == id)
            .map(|(_, state)| state)
    }

    /// The items this view projects through.
    pub(crate) fn projection_mut(&mut self, view: usize) -> Option<&mut UIProjection> {
        self.projections.get_mut(view)
    }

    /// The items the view at `view` projects through.
    pub(crate) fn projection(&self, view: usize) -> Option<&UIProjection> {
        self.projections.get(view)
    }
}

impl MountedUIInstance {
    /// What the collection `collection` holds, in projected order, or `None`
    /// when this document projects no such collection.
    pub fn collection_records(&self, collection: UICollectionId) -> Option<&[UICollectionRecord]> {
        self.collections.get(collection).map(|state| state.records.as_slice())
    }

    /// The range-selection anchor stored for the collection view at `view`.
    pub fn selection_anchor(&self, view: usize) -> Option<&UISelectionKey> {
        self.collections.projection(view)?.selection_anchor.as_ref()
    }

    /// Set or clear the range-selection anchor stored for the collection view.
    pub fn set_selection_anchor(&mut self, view: usize, key: Option<UISelectionKey>) {
        if let Some(projection) = self.collections.projection_mut(view) {
            projection.selection_anchor = key;
        }
    }

    /// Store `records` as what `collection` holds, reporting whether that
    /// changed what it held.
    pub(crate) fn write_collection_records(
        &mut self,
        collection: UICollectionId,
        records: Vec<UICollectionRecord>,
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
