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
#[cfg(feature = "script-spawn")]
pub mod script_spawn;

pub use acacia_api_desc::EditorIcons;
pub use acacia_derive::NodeComponent;
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub use canonicalize::canonicalize_node_components;
pub use error::NodeError;
#[cfg(feature = "dimension-2d")]
pub use file::TransformData2D;
#[cfg(feature = "dimension-3d")]
pub use file::TransformData3D;
pub use file::set_component_table_enabled;
pub use file::{
    COMPONENT_ENABLED_FIELD, COMPONENT_METADATA_TABLE, MAX_SERIALIZED_REFERENCE_ID,
    NODE_FILE_FORMAT, NodeData, NodeFile, NodeHeader, NodeSettings, SerializedReferenceEntry,
    SerializedReferenceTable, component_fields_without_metadata, component_table_enabled,
};
pub use instance::{NodeAsset, NodeAssetLoader, NodeInstanceSource};
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub use lazy::{LazyNodeFile, NodeSkeleton};
#[cfg(feature = "managed-scripting")]
pub use load::materialize_node_reference_table;
pub use load::{
    NodeInstantiationOptions, NodeInstantiationResult, NodeLoadResult, NodeRootPlacement,
    instantiate_node_file, instantiate_node_file_with_sources, node_file_root_dimension,
    require_node_format, validate_node_file,
};
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub use load::{
    instantiate_node_asset, instantiate_node_asset_with_sources, load_node, parse_node_file,
    peek_node_id, read_node_file,
};
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub use merge::{MergeResult, three_way_merge};
pub use node_component::{DescriptorField, DescriptorFieldGroup, NodeComponent};
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub use node_instance::expand_project_node_instances;
#[cfg(all(
    feature = "managed-scripting",
    any(feature = "authoring", all(test, feature = "std"))
))]
pub use node_instance::expand_project_node_instances_with_field_map;
#[cfg(feature = "scripting")]
pub use node_instance::remap_expanded_script_references;
pub use node_instance::{
    ExpandedNodeMeta, ExpandedSubtree, InstanceRootMeta, NodeInstanceResolver, OverrideDelta,
    expand_all_instances, expand_instance, is_native_script_name, remap_descendant_id,
};
#[cfg(feature = "managed-scripting")]
pub use node_instance::{
    expand_all_instances_with_field_map, normalize_node_data_script_fields,
    normalize_node_file_script_fields,
};
pub use operation::{NodeLoadOpState, NodeLoadOperation};
#[cfg(feature = "std")]
pub use plugin::load_node_async;
#[cfg(feature = "console")]
pub use plugin::register_node_console_commands;
pub use plugin::{
    InvalidDimensionEdgeKinds, LoadedNode, LoadedNodeOwner, LoadedNodeRegistry, NodeAssetReference,
    NodeDimension, NodeInitializationError, NodeMarker, NodePlugin, collect_node_asset_references,
    collect_resolvable_node_asset_references, create_node, ensure_node_runtime, initialize_node,
    is_node_entity, load_node_file_into_world, load_node_file_into_world_with_sources,
    loaded_node_id_for_root, mark_node_entities, mark_node_entity, mark_node_subtree,
    node_dimension, register_node_runtime_components, register_render_layers_node_descriptor,
    register_tags_descriptor, remove_loaded_node_owner_subtree, unload_node,
    validate_dimension_edge_kinds, validate_node_initialization,
};
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub use plugin::{load_node_into_world, save_world_node};
pub use policy::NodeLoadPolicy;
pub use registry::{
    AssetDependencyFn, DeserializeFn, NodeComponentDescriptor, NodeComponentRegistry,
    add_default_component, default_descriptor_key_for_component,
    default_descriptor_ref_for_component, has_component_by_key,
};
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub use registry::{DefaultFn, SerializeFn};
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub use save::{save_node, to_toml_string, write_node_file};
