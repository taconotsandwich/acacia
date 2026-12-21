//! Why a `NodeAsset` does not describe a valid UI node document.

use thiserror::Error;
use uuid::Uuid;

/// Every way a `NodeFile` or packed node payload can fail to describe a valid
/// UI document.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum UINodeDocumentError {
    #[error("ui node document: binary node decode failed: {detail}")]
    NodeBinaryDecode { detail: String },
    #[error("ui node document: binary node encode failed: {detail}")]
    NodeBinaryEncode { detail: String },
    #[error("ui node document: node file has no '{component}' root component")]
    MissingDocumentRoot { component: &'static str },
    #[error("ui node document: node file declares more than one '{component}' root")]
    DuplicateDocumentRoot { component: &'static str },
    #[error("ui node document: invalid component table '{component}' on node {node}: {detail}")]
    InvalidComponentTable {
        node: Uuid,
        component: &'static str,
        detail: String,
    },
    #[error("ui node document: node {node} must have general dimension, found {found:?}")]
    InvalidNodeDimension { node: Uuid, found: Option<String> },
    #[error("ui node document: duplicate node id {node}")]
    DuplicateNodeId { node: Uuid },
    #[error("ui node document: no nodes")]
    EmptyDocument,
    #[error("ui node document: root node {node} is not an element")]
    RootNotAnElement { node: Uuid },
    #[error("ui node document: root node {node} has a parent")]
    RootHasParent { node: Uuid },
    #[error("ui node document: unknown node {node}")]
    UnknownNode { node: Uuid },
    #[error("ui node document: node {node} is not the child its parent claims")]
    ParentMismatch { node: Uuid },
    #[error("ui node document: node {node} is not reachable from the root")]
    UnreachableNode { node: Uuid },
    #[error("ui node document: node {node} is not an element")]
    NotAnElement { node: Uuid },
    #[error("ui node document: local id {name} is declared twice")]
    DuplicateLocalId { name: String },
    #[error("ui node document: binding slot '{name}' is not the identity its name derives")]
    BindingSlotNotDerived { name: String },
    #[error("ui node document: the binding slot '{name}' is declared twice")]
    DuplicateBindingSlot { name: String },
    #[error("ui node document: binding slot index {index} is out of range")]
    BindingSlotOutOfRange { index: u32 },
    #[error("ui node document: binding target '{target}' on node {node} cannot carry this value")]
    InvalidBindingTarget { node: Uuid, target: String },
    #[error("ui node document: item template root {node} has a parent")]
    ItemTemplateRootHasParent { node: Uuid },
    #[error("ui node document: item template index {index} is out of range")]
    ItemTemplateOutOfRange { index: u32 },
    #[error("ui node document: duplicate item template index {index}")]
    DuplicateItemTemplate { index: u32 },
    #[error("ui node document: collection field {id} is not declared")]
    CollectionFieldOutOfRange { id: u32 },
    #[error("ui node document: the collection field '{name}' is declared twice")]
    DuplicateCollectionField { name: String },
    #[error("ui node document: collection field '{name}' is not the identity its name derives")]
    CollectionFieldNotDerived { name: String },
    #[error("ui node document: collection '{name}' is not the identity its name derives")]
    CollectionNotDerived { name: String },
    #[error("ui node document: invalid table at node {node}")]
    InvalidTable { node: Uuid },
    #[error("ui node document: package index {index} is out of range")]
    PackageOutOfRange { index: u32 },
    #[error("ui node document: unknown component instance {instance}")]
    UnknownInstance { instance: Uuid },
    #[error("ui node document: component instance {instance} does not nest inside an earlier one")]
    InstanceNotNested { instance: Uuid },
}
