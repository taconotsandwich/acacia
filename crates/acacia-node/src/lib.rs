pub mod binary;
pub mod error;
pub mod file;
mod instance;
pub mod lazy;
pub mod load;
pub mod merge;
pub mod node_instance;
pub mod operation;
pub mod plugin;
mod policy;
#[cfg(feature = "scripting")]
mod reference_persistence;
pub mod registry;
pub mod save;
pub mod schema;

pub use error::NodeError;
pub use file::{
    script_fields_without_metadata, script_table_enabled, set_script_table_enabled, NodeData,
    NodeFile, NodeHeader, NodeSettings, SerializedReferenceEntry, SerializedReferenceTable,
    Transform2DData, Transform3DData, MAX_SERIALIZED_REFERENCE_ID, NODE_FILE_FORMAT_V1,
    SCRIPT_ENABLED_FIELD, SCRIPT_METADATA_TABLE,
};
pub use instance::{NodeAsset, NodeAssetLoader};
pub use lazy::{LazyNodeFile, NodeSkeleton};
#[cfg(feature = "scripting")]
pub use load::materialize_node_reference_table;
pub use load::{
    instantiate_node_asset, instantiate_node_asset_with_sources, instantiate_node_file,
    instantiate_node_file_with_sources, load_node, node_file_root_dimension, parse_node_file,
    peek_node_id, read_node_file, require_node_format_v1, validate_node_file_v1,
    NodeInstantiationResult, NodeLoadResult,
};
pub use merge::{three_way_merge, MergeResult};
pub use node_instance::expand_project_node_instances;
pub use node_instance::{
    expand_all_instances, expand_instance, is_native_script_name, remap_descendant_id,
    ExpandedNodeMeta, ExpandedSubtree, InstanceRootMeta, NodeInstanceResolver, OverrideDelta,
};
#[cfg(feature = "scripting")]
pub use node_instance::{
    expand_all_instances_with_field_map, expand_project_node_instances_with_field_map,
    normalize_node_data_script_fields, normalize_node_file_script_fields,
};
pub use operation::{NodeLoadOpState, NodeLoadOperation};
#[cfg(feature = "console")]
pub use plugin::register_node_console_commands;
pub use plugin::{
    create_node, ensure_node_runtime, is_node_entity, load_node_async, load_node_file_into_world,
    load_node_file_into_world_with_sources, load_node_into_world, loaded_node_id_for_root,
    mark_node_entities, mark_node_entity, mark_node_subtree, node_dimension,
    register_layers_node_descriptor, register_node_runtime_components,
    remove_loaded_node_owner_subtree, save_world_node, unload_node, validate_dimension_edge_kinds,
    InvalidDimensionEdgeKinds, LoadedNode, LoadedNodeOwner, LoadedNodeRegistry, NodeDimension,
    NodeMarker, NodePlugin,
};
pub use policy::NodeLoadPolicy;
pub use registry::{
    default_descriptor_key_for_component, default_descriptor_ref_for_component, AssetDependencyFn,
    DefaultFn, DeserializeFn, NodeComponentDescriptor, NodeComponentRegistry, SerializeFn,
};
pub use save::{save_node, to_toml_string, write_node_file};
pub use schema::{
    component_type_id_from_name, descriptor_manifest_from_schemas, register_schema_components,
    ComponentSchema, FieldAttribute, FieldSchema, FieldType,
};
