//! Why a compiled document is not one.

use thiserror::Error;

/// Every way compiled bytes can fail to describe a document.
///
/// A compiled document is only ever built through this validation, so no
/// consumer has to defend itself against an index that does not resolve.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum CompiledUIDocumentError {
    #[error("compiled ui document: binding target '{target}' on node {node} cannot carry this value")]
    InvalidBindingTarget { node: u32, target: String },
    #[error("compiled ui document: invalid table at node {node}")]
    InvalidTable { node: u32 },
    #[error("compiled ui document: {0}")]
    Decode(#[source] acacia_binary::BinaryError),
    #[error("compiled ui document: {0}")]
    Encode(#[source] acacia_binary::BinaryError),
    #[error("compiled ui document: unsupported version {found}; expected {expected}")]
    UnsupportedSchemaVersion { found: u32, expected: u32 },
    #[error("compiled ui document: no nodes")]
    EmptyDocument,
    #[error("compiled ui document: root node {node} is not an element")]
    RootNotAnElement { node: u32 },
    #[error("compiled ui document: root node {node} has a parent")]
    RootHasParent { node: u32 },
    #[error("compiled ui document: string {id} is out of range")]
    StringOutOfRange { id: u32 },
    #[error("compiled ui document: node {id} is out of range")]
    NodeOutOfRange { id: u32 },
    #[error("compiled ui document: node {node} is not the child its parent claims")]
    ParentMismatch { node: u32 },
    #[error("compiled ui document: node {node} is not reachable from the root")]
    UnreachableNode { node: u32 },
    #[error("compiled ui document: node {node} is not an element")]
    NotAnElement { node: u32 },
    #[error("compiled ui document: local id {name} is declared twice")]
    DuplicateLocalId { name: String },
    #[error("compiled ui document: element {element} has two text slots")]
    DuplicateTextSlot { element: u32 },
    #[error("compiled ui document: text slot {text} is not a text child of element {element}")]
    TextSlotNotAChild { element: u32, text: u32 },
    #[error("compiled ui document: binding slot '{name}' is not the identity its name derives")]
    BindingSlotNotDerived { name: String },
    #[error("compiled ui document: the binding slot '{name}' is declared twice")]
    DuplicateBindingSlot { name: String },
    #[error("compiled ui document: binding slot index {index} is out of range")]
    BindingSlotOutOfRange { index: u32 },
    #[error("compiled ui document: item template root {node} has a parent")]
    ItemTemplateRootHasParent { node: u32 },
    #[error("compiled ui document: item template index {index} is out of range")]
    ItemTemplateOutOfRange { index: u32 },
    #[error("compiled ui document: collection field {id} is not declared")]
    CollectionFieldOutOfRange { id: u32 },
    #[error("compiled ui document: the collection field '{name}' is declared twice")]
    DuplicateCollectionField { name: String },
    #[error("compiled ui document: collection field '{name}' is not the identity its name derives")]
    CollectionFieldNotDerived { name: String },
    #[error("compiled ui document: collection '{name}' is not the identity its name derives")]
    CollectionNotDerived { name: String },
    #[error("compiled ui document: package index {index} is out of range")]
    PackageOutOfRange { index: u32 },
    #[error("compiled ui document: component instance {id} is out of range")]
    InstanceOutOfRange { id: u32 },
    #[error("compiled ui document: component instance {id} does not nest inside an earlier one")]
    InstanceNotNested { id: u32 },
    #[error("compiled ui document: stylesheet link {index} is not at a place among the inline styles")]
    StylesheetLinkOutOfPlace { index: u32 },
    #[error("compiled ui document: {locations} source locations for {nodes} nodes")]
    SourceLocationCountMismatch { nodes: usize, locations: usize },
}
