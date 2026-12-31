#![forbid(unsafe_code)]
#![cfg_attr(not(feature = "std"), no_std)]
#![warn(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    clippy::alloc_instead_of_core
)]

extern crate alloc;

#[cfg(all(test, not(feature = "std")))]
extern crate std;

// `#[derive(NodeComponent)]` expands to `::acacia_node::` paths so component
// crates resolve them uniformly; this makes those paths resolve inside the
// crate that owns the trait as well.
extern crate self as acacia_node;

// Derive macros emit paths into this module.
#[doc(hidden)]
pub mod __private {
    pub use alloc::string::String;
}

pub mod binary;
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub mod canonicalize;
pub mod error;
pub mod file;
mod instance;
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub mod lazy;
pub mod load;
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub mod merge;
pub mod name;
pub mod node_component;
pub mod node_instance;
pub mod operation;
pub mod plugin;
mod policy;
#[cfg(feature = "managed-scripting")]
mod reference_persistence;
pub mod registry;
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub mod save;

pub use acacia_api_desc::EditorIcons;
pub use acacia_derive::NodeComponent;
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub use canonicalize::canonicalize_node_components;
pub use error::NodeError;
pub use file::metadata::{component_fields_without_metadata, component_table_enabled, set_component_table_enabled};
#[cfg(feature = "dimension-2d")]
pub use file::transforms::TransformData2D;
#[cfg(feature = "dimension-3d")]
pub use file::transforms::TransformData3D;
pub use file::{
    COMPONENT_ENABLED_FIELD, COMPONENT_METADATA_TABLE, ComponentPayloadError, MAX_SERIALIZED_REFERENCE_ID,
    NODE_FILE_FORMAT, NodeData, NodeFile, NodeHeader, NodeSettings, SerializedReferenceEntry, SerializedReferenceError,
    SerializedReferenceTable, UI_DOCUMENT_COMPONENT, normalize_component_field_value, stable_component_payload,
    stable_node_uuid,
};
pub use instance::{NodeAsset, NodeAssetLoader, NodeInstanceSource};
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub use lazy::{LazyNodeFile, NodeSkeleton};
pub use load::NodeRootPlacement;
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub use load::components::load_node;
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub use load::format::parse_node_file;
pub use load::format::{require_node_format, validate_node_file};
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub use load::instantiate::{instantiate_node_asset, instantiate_node_asset_with_sources};
pub use load::instantiate::{instantiate_node_file, instantiate_node_file_with_sources};
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub use load::remap::read_node_file;
#[cfg(feature = "managed-scripting")]
pub use load::validation::materialize_node_reference_table;
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub use load::validation::peek_node_id;
pub use load::validation::{
    NodeInstantiationOptions, NodeInstantiationResult, NodeLoadResult, node_file_root_dimension,
};
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub use merge::{MergeResult, three_way_merge};
pub use node_component::{DescriptorField, DescriptorFieldGroup, NodeComponent};
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub use node_instance::expand_project_node_instances;
pub use node_instance::{
    ExpandedNodeMeta, ExpandedSubtree, InstanceRootMeta, NodeInstanceResolver, OverrideDelta, expand_all_instances,
    expand_instance, is_native_script_name, remap_descendant_id, remap_expanded_component_references,
};
#[cfg(feature = "scripting")]
pub use node_instance::{
    ScriptLayerNormalizer, ScriptSchemas, expand_all_instances_with_schemas, normalize_node_script_layers,
    remap_expanded_script_references, validate_script_owners,
};
#[cfg(feature = "managed-scripting")]
pub use node_instance::{normalize_node_data_script_fields, normalize_node_file_script_fields};
pub use operation::{NodeLoadOpState, NodeLoadOperation};
#[cfg(feature = "std")]
pub use plugin::load_node_async;
#[cfg(feature = "console")]
pub use plugin::register_node_console_commands;
pub use plugin::{
    InvalidDimensionEdgeKinds, LoadedNode, LoadedNodeOwner, LoadedNodeRegistry, NodeAssetReference, NodeDimension,
    NodeInitializationError, NodeMarker, NodePlugin, NodeRole, NodesOutsideRole, RoleIssue,
    collect_node_asset_references, collect_resolvable_node_asset_references, collect_value_asset_ids, create_node,
    empty_node_references, ensure_node_runtime, initialize_node, is_node_entity, load_node_file_into_world,
    load_node_file_into_world_with_sources, load_registered_node_file, loaded_node_id_for_root, mark_node_entities,
    mark_node_entity, mark_node_subtree, node_dimension, nodes_outside_role, register_node_role_descriptor,
    register_node_runtime_components, register_render_layers_node_descriptor, register_tags_descriptor, remove_nodes,
    unload_node, validate_dimension_edge_kinds, validate_node_initialization,
};
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub use plugin::{load_node_into_world, save_world_node};
pub use policy::{NodeLoadPolicy, UnloadedComponent};
pub use registry::{
    AssetDependencyFn, DeserializeFn, NodeComponentDescriptor, NodeComponentRegistry, add_default_component,
    has_component_by_key,
};
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub use registry::{DefaultFn, SerializeFn};
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub use save::{ChangedNodes, NodeWatch, save_node, to_toml_string, write_node_file};

pub use plugin::preparation::ScenePreparers;

pub mod engine;
pub mod script;
