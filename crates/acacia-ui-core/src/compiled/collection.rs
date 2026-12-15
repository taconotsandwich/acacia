//! Item templates and the elements that project them.
//!
//! A collection is authored in three places and compiled into one shape here:
//! a `<template>` states what one record looks like, an element states
//! which collection it repeats and which template it repeats, and the binding
//! attributes inside the template state where each value comes from. None of
//! that survives as text -- a name becomes an identity, a field becomes a
//! [`UICollectionFieldId`], and the template becomes a subgraph of the same
//! node table every other element lives in, reachable only from here.
//!
//! The template's nodes are deliberately not children of anything. A mounted
//! instance walks the document from its root, so a template is never mounted
//! by being present; it is mounted by being projected, once per record.

use serde::{Deserialize, Serialize};

use acacia_ui_api::{UICollectionFieldId, UICollectionId};

use crate::compiled::binding::{CompiledBindingKind, CompiledBindingTarget};
use crate::compiled::node::CompiledNodeId;
use crate::compiled::strings::CompiledStringId;

/// One compiled `<template>`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompiledItemTemplate {
    /// The name `acacia-item-template` names it by.
    pub name: CompiledStringId,
    /// The template's single root element.
    pub root: CompiledNodeId,
}

/// Where one binding inside an item template reads its value.
///
/// A record carries its key beside its fields, so identity never depends on a
/// field a caller may rewrite, and the position a record was projected at is
/// the runtime's answer rather than anything the record holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CompiledItemSource {
    /// One field of the record, by the identity its name derives.
    Field(UICollectionFieldId),
    /// The record's own key.
    Key,
    /// The record's position among the ones being projected, from zero.
    Index,
}

impl CompiledItemSource {
    /// The authored reference this source was written as.
    ///
    /// Only a field carries a name of its own, so the caller supplies it; the
    /// other two spell themselves.
    pub fn authored(self, field: &str) -> String {
        match self {
            Self::Field(_) => format!("{ITEM_REFERENCE}.{field}"),
            Self::Key => KEY_REFERENCE.to_owned(),
            Self::Index => INDEX_REFERENCE.to_owned(),
        }
    }

    /// The kind this source supplies for a binding of kind `target`.
    ///
    /// A field carries whatever the target it first drove carries. A key and
    /// an index each carry one kind, and each also has a text spelling, so a
    /// text target may read them. Nothing else converts: a value that is not
    /// what the target holds is rejected while the document compiles rather
    /// than coerced while it runs.
    pub fn supplies(self, target: CompiledBindingKind) -> bool {
        match self {
            Self::Field(_) => true,
            Self::Key => matches!(target, CompiledBindingKind::CollectionKey | CompiledBindingKind::Text),
            Self::Index => matches!(target, CompiledBindingKind::Integer | CompiledBindingKind::Text),
        }
    }
}

/// The authored reference that reads a record's fields.
pub const ITEM_REFERENCE: &str = "$item";

/// The authored reference that reads a record's key.
pub const KEY_REFERENCE: &str = "$key";

/// The authored reference that reads a record's projected position.
pub const INDEX_REFERENCE: &str = "$index";

/// One binding attribute inside an item template.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompiledItemBinding {
    /// Which template the element belongs to.
    pub template: u32,
    /// The element inside that template carrying the binding.
    pub element: CompiledNodeId,
    /// The property or inline custom property it drives on that element.
    pub target: CompiledBindingTarget,
    /// Where the value comes from.
    pub source: CompiledItemSource,
    /// Whether to negate the Boolean item value before driving `target`.
    pub inverted: bool,
}

/// One element that projects a collection.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CompiledCollectionView {
    /// The element `acacia-items` stands on.
    pub element: CompiledNodeId,
    /// The identity the collection's name derives.
    pub collection: UICollectionId,
    /// The authored collection name.
    pub name: CompiledStringId,
    /// Which template each record is projected through.
    pub template: u32,
    /// Overscan rows outside the viewport for virtualized views, or `None` for
    /// eager non-virtualized collections. Row height and intrinsic estimate are
    /// resolved at mount from CSS on the item template root.
    pub overscan: Option<u32>,
}

/// How a collection measures rows before deciding which copies to mount.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum CompiledListLayout {
    /// Every row occupies the same authored height.
    Fixed { height: f32, overscan: u32 },
    /// Rows begin at an estimate and retain their measured height by key.
    Variable { estimate: f32, overscan: u32 },
}

impl CompiledListLayout {
    pub fn estimate(self) -> f32 {
        match self {
            Self::Fixed { height, .. } => height,
            Self::Variable { estimate, .. } => estimate,
        }
    }

    pub fn overscan(self) -> usize {
        match self {
            Self::Fixed { overscan, .. } | Self::Variable { overscan, .. } => overscan as usize,
        }
    }

    pub fn is_valid(self) -> bool {
        self.estimate().is_finite() && self.estimate() > 0.0
    }
}

/// One record field the document reads.
///
/// A field is interned once per document: two templates reading `$item.label`
/// read one field, and a document that binds one name to two kinds is rejected
/// rather than compiled into a record whose values depend on where they land.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompiledCollectionField {
    /// The identity the field's name derives.
    pub id: UICollectionFieldId,
    /// The authored field name.
    pub name: CompiledStringId,
    /// The kind every binding that reads it agrees the field carries.
    pub kind: CompiledBindingKind,
}
