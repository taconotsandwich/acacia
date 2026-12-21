//! Item templates, collection views, and tables inside a UI node document.

use acacia_ui_api::{UICollectionFieldId, UICollectionId};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::binding::{UIBindingKind, UIBindingTarget};

pub const ITEM_REFERENCE: &str = "$item";
pub const KEY_REFERENCE: &str = "$key";
pub const INDEX_REFERENCE: &str = "$index";

/// One `<template>` root node inside a UI node document.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UIItemTemplateDef {
    pub name: String,
    pub root: Uuid,
}

/// Where one binding inside an item template reads its value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum UIItemSource {
    Field(UICollectionFieldId),
    Key,
    Index,
}

impl UIItemSource {
    pub fn authored(self, field: &str) -> String {
        match self {
            Self::Field(_) => format!("{ITEM_REFERENCE}.{field}"),
            Self::Key => KEY_REFERENCE.to_owned(),
            Self::Index => INDEX_REFERENCE.to_owned(),
        }
    }

    pub fn supplies(self, target: UIBindingKind) -> bool {
        match self {
            Self::Field(_) => true,
            Self::Key => matches!(target, UIBindingKind::CollectionKey | UIBindingKind::Text),
            Self::Index => matches!(target, UIBindingKind::Integer | UIBindingKind::Text),
        }
    }
}

/// One binding attribute inside an item template.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UIItemBindingDef {
    pub template: u32,
    pub element: Uuid,
    pub target: UIBindingTarget,
    pub source: UIItemSource,
    pub inverted: bool,
}

/// One element that projects a collection.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UICollectionViewDef {
    pub element: Uuid,
    pub collection: UICollectionId,
    pub name: String,
    pub template: u32,
    pub overscan: Option<u32>,
}

/// How a collection measures rows before deciding which copies to mount.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum UIListLayout {
    Fixed { height: f32, overscan: u32 },
    Variable { estimate: f32, overscan: u32 },
}

impl UIListLayout {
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

/// One record field the document's templates read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UICollectionFieldDef {
    pub id: UICollectionFieldId,
    pub name: String,
    pub kind: UIBindingKind,
}

/// One column in a collection-backed HTML table.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UITableColumnDef {
    pub name: String,
    pub header: Uuid,
    pub cell: Uuid,
    pub field: UICollectionFieldId,
    pub sortable: bool,
}

/// One collection-backed HTML table definition.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UITableDef {
    pub view: Uuid,
    pub header: Uuid,
    pub columns: Vec<UITableColumnDef>,
}
