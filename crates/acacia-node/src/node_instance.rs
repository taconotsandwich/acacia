//! Node asset instance expansion and per-property override merging.

mod expand;
mod normalize;
#[cfg(feature = "scripting")]
mod script_references;
mod types;

pub use expand::{InstanceRootMeta, expand_all_instances, expand_instance};
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub use normalize::expand_project_node_instances;
#[cfg(feature = "scripting")]
pub(crate) use normalize::normalize_loaded_script_layers;
pub use normalize::{NodeInstanceResolver, SELF_KEY, is_native_script_name};
#[cfg(feature = "scripting")]
pub use normalize::{
    ScriptLayerNormalizer, ScriptSchemas, expand_all_instances_with_schemas, normalize_node_script_layers,
};
#[cfg(feature = "managed-scripting")]
pub use normalize::{normalize_node_data_script_fields, normalize_node_file_script_fields};
#[cfg(feature = "scripting")]
pub use script_references::remap_expanded_script_references;
pub use types::{ExpandedNodeMeta, ExpandedSubtree, OVERRIDE_SCHEMA, OverrideDelta, remap_descendant_id};

#[cfg(all(test, feature = "std", feature = "dimension-2d", feature = "dimension-3d"))]
#[path = "tests/node_instance/dimension_tests/mod.rs"]
mod dimension_tests;
#[cfg(all(test, feature = "std"))]
#[path = "tests/node_instance/expansion_tests/mod.rs"]
mod expansion_tests;
#[cfg(all(test, feature = "std"))]
#[path = "tests/node_instance/scripting_tests/mod.rs"]
mod scripting_tests;
#[cfg(all(test, feature = "std"))]
#[path = "tests/node_instance/test_support/mod.rs"]
mod test_support;
