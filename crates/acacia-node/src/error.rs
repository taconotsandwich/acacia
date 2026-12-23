use alloc::boxed::Box;
use alloc::string::String;
use core::error::Error as CoreError;

use thiserror::Error;

use crate::file::NODE_FILE_FORMAT;
use crate::node_instance::OVERRIDE_SCHEMA;

#[derive(Debug, Error)]
pub enum NodeError {
    #[error("scene preparation failed: {0}")]
    Preparation(#[source] Box<dyn CoreError + Send + Sync>),

    #[cfg(any(feature = "authoring", all(test, feature = "std")))]
    #[error("TOML parse error: {0}")]
    TomlParse(#[from] toml::de::Error),

    #[cfg(any(feature = "authoring", all(test, feature = "std")))]
    #[error("TOML serialization error: {0}")]
    TomlSerialize(#[from] toml::ser::Error),

    #[error("missing parent UUID: {0}")]
    MissingParent(uuid::Uuid),

    #[error("unknown component: {0}")]
    UnknownComponent(String),

    /// A component whose engine package the project does not enable, in a file
    /// a [`NodeLoadPolicy`](crate::NodeLoadPolicy) applies to.
    #[error("{0}")]
    DisabledComponent(String),

    /// A node whose role conflicts with the one it inherits, or does not
    /// decode.
    #[error("{0}")]
    InvalidNodeRole(String),

    #[error("'{group}' is a group of components, not a component; add one of {members}")]
    ComponentGroup { group: String, members: String },

    #[error("component deserialization error: {component}: {message}")]
    ComponentDeserialize { component: String, message: String },

    #[error("component serialization error: {component}: {message}")]
    ComponentSerialize { component: String, message: String },

    #[error("node value deserialization error: {0}")]
    ValueDeserialize(String),

    #[error("script field normalization error for {script}: {message}")]
    ScriptFieldNormalization { script: String, message: String },

    #[error("node {node} authored fields for script {script}, but no selected script host owns that script")]
    UnclaimedScriptFields { node: uuid::Uuid, script: String },

    #[error("script fields for {script} on node {node} must be a table")]
    InvalidScriptFields { node: uuid::Uuid, script: String },

    #[error("script metadata for {script} on node {node} is invalid: {message}")]
    InvalidScriptMetadata {
        node: uuid::Uuid,
        script: String,
        message: String,
    },

    #[error("expanded node instance has an ambiguous reference for source node {source_node} in scope {source_scope}")]
    AmbiguousInstanceReference {
        source_scope: uuid::Uuid,
        source_node: uuid::Uuid,
    },

    #[error("node {node} managed script {script} cannot be serialized: {message}")]
    ScriptStorage {
        node: uuid::Uuid,
        script: String,
        message: String,
    },

    #[error("node {node} serialized reference table requires a loaded scripting field map")]
    ReferenceFieldMapRequired { node: uuid::Uuid },

    #[error("node {node} serialized reference table is invalid: {message}")]
    ReferenceTable { node: uuid::Uuid, message: String },

    #[cfg(feature = "std")]
    #[error("I/O error: {0}")]
    IO(#[from] std::io::Error),

    #[error("NodeComponentRegistry missing")]
    ComponentRegistryMissing,

    #[error("LoadedNodeRegistry missing")]
    LoadedNodeRegistryMissing,

    #[error("node instantiation targets must cover every source node exactly once")]
    InvalidInstantiationTargets,

    #[error("node instantiation target {0:?} is not an unused entity reservation")]
    InvalidInstantiationTarget(acacia_core::Entity),

    #[error("duplicate UUID: {0}")]
    DuplicateUuid(uuid::Uuid),

    #[error("cyclic instance detected: {0}")]
    CyclicInstance(String),

    #[error("node instance {0:?} requires an instance resolver")]
    InstanceResolverRequired(String),

    #[error("binary serialization error: {0}")]
    BinarySer(String),

    #[error("binary deserialization error: {0}")]
    BinaryDe(String),

    #[error("duplicate node ID: {0} is already loaded")]
    DuplicateNodeId(uuid::Uuid),

    #[error("mixed-dimension hierarchy: child {child} has a different transform type than parent {parent}")]
    MixedDimensionHierarchy { child: uuid::Uuid, parent: uuid::Uuid },

    #[error("node {0} has both [node.transform_3d] and [node.transform_2d]; pick one")]
    ConflictingTransforms(uuid::Uuid),

    #[error("node file must have exactly 1 root node, found {0}")]
    InvalidRootCount(usize),

    #[error("node file: unsupported version {0}; expected {NODE_FILE_FORMAT}")]
    UnknownFormatVersion(u32),

    #[error("node {0} is missing the required `dimension` key (the node format requires it on every node)")]
    MissingDimension(uuid::Uuid),

    #[error("node {node} has unknown dimension {value:?}; valid values are \"general\", \"2d\", \"3d\"")]
    UnknownDimension { node: uuid::Uuid, value: String },

    #[error("node {node} uses dimension {dimension:?}, but this player was built without that dimension slice")]
    UnavailableDimension { node: uuid::Uuid, dimension: &'static str },

    #[error("node {node} declares dimension \"{dimension}\" but {detail}")]
    DimensionTransformMismatch {
        node: uuid::Uuid,
        dimension: String,
        detail: String,
    },

    #[error("dimension hierarchy violation: {child} ({child_kind}) cannot be a child of {parent} ({parent_kind})")]
    InvalidDimensionEdge {
        child: uuid::Uuid,
        child_kind: String,
        parent: uuid::Uuid,
        parent_kind: String,
    },

    #[error("cannot serialize node \"{name}\" ({node}): {detail}")]
    MarkerComponentMismatch {
        node: uuid::Uuid,
        name: String,
        detail: String,
    },

    #[error(
        "instance override for node {node} contains a `dimension` key; a node's kind is defined solely by its source file and is not overridable"
    )]
    DimensionNotOverridable { node: uuid::Uuid },

    #[error("instance override delta: version is missing")]
    MissingOverrideSchema,

    #[error("instance override delta: version must be an integer")]
    InvalidOverrideSchemaType,

    #[error("instance override delta: unsupported version {0}; expected {OVERRIDE_SCHEMA}")]
    UnknownOverrideSchema(i64),

    #[error("invalid instance override at `{path}`: expected {expected}")]
    InvalidOverrideShape { path: String, expected: &'static str },

    #[error("instance {detail} override targets {node} ({node_kind}), which does not accept it")]
    InvalidTransformOverride {
        node: uuid::Uuid,
        node_kind: String,
        detail: String,
    },

    #[error(
        "root placement (root_transform / WorldPose) is only valid for a 3D-rooted asset; the root {node} is {root_kind}"
    )]
    InvalidRootPlacement { node: uuid::Uuid, root_kind: String },
}
