use acacia_app::{App, Plugin};
use acacia_ecs::Phase;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_ecs::World;

#[cfg(feature = "console")]
#[path = "plugin/console.rs"]
mod console;
#[path = "plugin/descriptors.rs"]
mod descriptors;
#[path = "plugin/initialize.rs"]
mod initialize;
#[path = "plugin/lifecycle.rs"]
mod lifecycle;
pub(crate) mod preparation;
#[cfg(feature = "std")]
pub(crate) mod readiness;
#[path = "plugin/registry.rs"]
mod registry;
mod role;
#[path = "plugin/runtime.rs"]
mod runtime;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
#[path = "plugin/splines.rs"]
pub mod splines;
mod tags;
#[path = "plugin/world_io.rs"]
mod world_io;
#[doc(hidden)]
#[cfg(feature = "std")]
pub use readiness::SceneAssetReferences;

#[cfg(feature = "console")]
pub use console::register_node_console_commands;
pub use initialize::{NodeInitializationError, initialize_node, validate_node_initialization};
#[cfg(feature = "std")]
pub use lifecycle::load_node_async;
pub use lifecycle::{
    NodeAssetReference, collect_node_asset_references, collect_resolvable_node_asset_references,
    load_registered_node_file, unload_node,
};
pub use registry::{LoadedNode, LoadedNodeOwner, LoadedNodeRegistry, NodeDimension, NodeMarker};
#[cfg(feature = "std")]
pub(crate) use runtime::with_removed_node_component_registry;
pub use runtime::{
    InvalidDimensionEdgeKinds, create_node, ensure_node_runtime, is_node_entity, loaded_node_id_for_root,
    mark_node_entities, mark_node_entity, mark_node_subtree, node_dimension, register_node_runtime_components,
    validate_dimension_edge_kinds,
};
pub use world_io::{load_node_file_into_world, load_node_file_into_world_with_sources};
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub use world_io::{load_node_into_world, save_world_node};

pub use descriptors::register_render_layers_node_descriptor;

// The disabled-descriptor helper is registered via `runtime::ensure_node_runtime`
// through the direct `descriptors` path; this crate-internal re-export exists only
// so the loader's error-variant tests can reach it as
// `crate::plugin::register_disabled_node_descriptor`.
#[cfg(all(test, feature = "std", feature = "dimension-3d"))]
pub(crate) use descriptors::register_disabled_node_descriptor;

use lifecycle::{loaded_node_system, node_load_operation_tick_system};

#[cfg(all(test, feature = "std"))]
use lifecycle::collect_node_asset_refs;

/// Plugin that registers the node component registry and built-in serializable components.
pub struct NodePlugin;

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
fn propagate_transforms_system(world: &mut World) {
    #[cfg(feature = "dimension-3d")]
    world.propagate_transforms_3d();
    #[cfg(feature = "dimension-2d")]
    world.propagate_transforms_2d();
}

impl Plugin for NodePlugin {
    fn build(&self, app: &mut App) {
        ensure_node_runtime(&mut app.world);
        app.add_exclusive_system(Phase::EarlyUpdate, node_load_operation_tick_system);
        #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
        app.add_exclusive_system_to_set(Phase::PreRender, "PropagateTransforms", propagate_transforms_system);
        app.add_exclusive_system(Phase::PostRender, loaded_node_system);
    }
}

#[cfg(all(test, feature = "std"))]
#[path = "tests/plugin/mod.rs"]
mod tests;

pub use role::{
    NodeRole, NodesOutsideRole, RoleIssue, empty_node_references, nodes_outside_role, register_node_role_descriptor,
    remove_nodes,
};
pub use tags::register_tags_descriptor;
