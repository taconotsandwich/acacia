use alloc::vec;
use alloc::vec::Vec;

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_api_desc as desc;
use acacia_core::__private::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use acacia_core::Entity;
use acacia_ecs::disable::Disabled;
use acacia_ecs::hierarchy::{Children, Parent};
#[cfg(feature = "dimension-2d")]
use acacia_ecs::transform2d::{GlobalTransform2D, LocalTransform2D};
#[cfg(feature = "dimension-3d")]
use acacia_ecs::transform3d::{GlobalTransform3D, LocalTransform3D};
use acacia_ecs::{DynamicComponents, World};
use acacia_ecs::{Name, RenderLayers, Tags};
#[cfg(feature = "std")]
use acacia_loader::AssetServer;
use uuid::Uuid;

use crate::error::NodeError;
#[cfg(feature = "std")]
use crate::instance::NodeAssetLoader;
use crate::instance::{NodeInstance, NodeInstanceSource};
use crate::plugin::descriptors::{
    register_disabled_node_descriptor, register_render_layers_node_descriptor,
};
use crate::plugin::registry::{LoadedNodeOwner, LoadedNodeRegistry, NodeDimension, NodeMarker};
use crate::registry::NodeComponentRegistry;

pub fn register_node_runtime_components(world: &mut World) {
    world.register_clonable_component::<NodeMarker>("NodeMarker");
    world.register_clonable_component::<NodeDimension>("NodeDimension");
    #[cfg(feature = "dimension-3d")]
    {
        world.register_clonable_component::<LocalTransform3D>("LocalTransform3D");
        world.register_clonable_component::<GlobalTransform3D>("GlobalTransform3D");
    }
    #[cfg(feature = "dimension-2d")]
    {
        world.register_clonable_component::<LocalTransform2D>("LocalTransform2D");
        world.register_clonable_component::<GlobalTransform2D>("GlobalTransform2D");
    }
    world.register_clonable_component::<RenderLayers>("RenderLayers");
    world.register_component::<Parent>("Parent");
    world.register_component::<Children>("Children");
    Name::register(world);
    Tags::register(world);
    world.register_clonable_component::<Disabled>("Disabled");
    NodeInstance::register(world);
    NodeInstanceSource::register(world);
}

/// Resolve an entity's node-dimension marker to its wire code, for the
/// scripting-core dimension guard. `None` means the entity is dead or carries
/// no marker (a raw, non-node ECS entity), which the guard treats as
/// unconstrained.
#[cfg(feature = "scripting")]
fn lookup_node_dimension_code(world: &World, entity: Entity) -> Option<u8> {
    node_dimension(world, entity).map(NodeDimension::as_u8)
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
macro_rules! transform_descriptor {
    ($name:literal, $classification:ident, $dimension:ident) => {
        desc::component_descriptor!(
            crate::registry::default_descriptor_key_for_component($name),
            $name,
            $name,
            desc::ComponentCategory::Custom("node".into()),
            desc::ComponentClassification::$classification(),
            desc::ComponentDimension::$dimension,
        )
        .with_icon(desc::EditorIcons::ARROWS_POINTING_OUT)
    };
}

/// [`validate_dimension_edge_kinds`] over wire codes, for the scripting-core
/// parent guard. An unknown code is refused.
#[cfg(feature = "scripting")]
fn dimension_edge_allowed(child: u8, parent: u8) -> bool {
    match (
        NodeDimension::from_u8(child),
        NodeDimension::from_u8(parent),
    ) {
        (Some(child), Some(parent)) => validate_dimension_edge_kinds(child, parent).is_ok(),
        _ => false,
    }
}

pub fn ensure_node_runtime(world: &mut World) {
    register_node_runtime_components(world);
    world.register_clonable_component::<LoadedNodeOwner>("LoadedNodeOwner");
    DynamicComponents::register(world);

    // Install the authoritative dimension lookup and edge rule so the
    // scripting-core write paths (deferred flush, immediate transform/parent
    // setters) consult the marker before inserting a transform or wiring a
    // parent edge. Idempotent. Without the `scripting` feature there are no
    // scripting-core write paths to guard, so nothing is installed.
    #[cfg(feature = "scripting")]
    {
        acacia_scripting_core::node_guard::install_dimension_lookup(lookup_node_dimension_code);
        acacia_scripting_core::node_guard::install_dimension_edge_rule(dimension_edge_allowed);
    }

    let mut registry = world
        .remove_resource::<NodeComponentRegistry>()
        .unwrap_or_default();
    // The transform components are the node's dimension itself, so they declare
    // it explicitly: a general node carries no transform of any kind. The engine
    // owns them too: the local transform is saved as the node's transform table
    // and the global one is derived from it, so the editor's Add Component
    // picker never offers either.
    #[cfg(feature = "dimension-3d")]
    {
        if registry.get_by_name("LocalTransform3D").is_none() {
            registry.register_with_component_descriptor::<LocalTransform3D>(
                "LocalTransform3D",
                transform_descriptor!("LocalTransform3D", hidden_serializable, Requires3D),
            );
        }
        if registry.get_by_name("GlobalTransform3D").is_none() {
            registry.register_with_component_descriptor::<GlobalTransform3D>(
                "GlobalTransform3D",
                transform_descriptor!("GlobalTransform3D", runtime_only, Requires3D),
            );
        }
    }
    #[cfg(feature = "dimension-2d")]
    {
        if registry.get_by_name("LocalTransform2D").is_none() {
            registry.register_with_component_descriptor::<LocalTransform2D>(
                "LocalTransform2D",
                transform_descriptor!("LocalTransform2D", hidden_serializable, Requires2D),
            );
        }
        if registry.get_by_name("GlobalTransform2D").is_none() {
            registry.register_with_component_descriptor::<GlobalTransform2D>(
                "GlobalTransform2D",
                transform_descriptor!("GlobalTransform2D", runtime_only, Requires2D),
            );
        }
    }
    if registry.get_by_name("acacia.core.Disabled").is_none() {
        register_disabled_node_descriptor(&mut registry);
    }
    register_render_layers_node_descriptor(&mut registry);
    super::tags::register_tags_descriptor(&mut registry);
    world.insert_resource(registry);

    ensure_node_asset_server(world);

    if world.get_resource::<LoadedNodeRegistry>().is_none() {
        world.insert_resource(LoadedNodeRegistry::new());
    }
}

#[cfg(feature = "std")]
fn ensure_node_asset_server(world: &mut World) {
    if world.get_resource::<AssetServer>().is_none() {
        world.insert_resource(AssetServer::new());
    }
    world
        .resource_mut::<AssetServer>()
        .register_loader(NodeAssetLoader);
}

#[cfg(not(feature = "std"))]
fn ensure_node_asset_server(_world: &mut World) {}

pub fn create_node(world: &mut World, dimension: NodeDimension) -> Entity {
    super::validate_node_initialization(world, None, dimension)
        .expect("node dimension must be enabled in this runtime");
    let entity = world.spawn();
    super::initialize_node(world, entity, dimension)
        .expect("a newly spawned entity has no conflicting node state");
    entity
}

pub fn mark_node_entity(world: &mut World, entity: Entity) {
    if !world.is_alive(entity) {
        return;
    }
    world.register_clonable_component::<NodeMarker>("NodeMarker");
    world.add_component(entity, NodeMarker);
}

pub fn mark_node_entities(world: &mut World, entities: &[Entity]) {
    world.register_clonable_component::<NodeMarker>("NodeMarker");
    for &entity in entities {
        if world.is_alive(entity) {
            world.add_component(entity, NodeMarker);
        }
    }
}

pub fn mark_node_subtree(world: &mut World, root: Entity) {
    let mut stack = vec![root];
    while let Some(entity) = stack.pop() {
        if !world.is_alive(entity) {
            continue;
        }

        let children = world
            .get_component::<Children>(entity)
            .map(|children| children.0.iter().copied().collect::<Vec<_>>())
            .unwrap_or_default();
        mark_node_entity(world, entity);
        stack.extend(children);
    }
}

pub fn remove_loaded_node_owner_subtree(world: &mut World, root: Entity) {
    let mut stack = vec![root];
    while let Some(entity) = stack.pop() {
        if !world.is_alive(entity) {
            continue;
        }

        let children = world
            .get_component::<Children>(entity)
            .map(|children| children.0.iter().copied().collect::<Vec<_>>())
            .unwrap_or_default();
        world.remove_component::<LoadedNodeOwner>(entity);
        stack.extend(children);
    }
}

pub fn is_node_entity(world: &World, entity: Entity) -> bool {
    world.is_alive(entity) && world.get_component::<NodeMarker>(entity).is_some()
}

/// Return the dimension marker for a node entity, or `None` if the entity is
/// dead or carries no `NodeDimension` marker.
pub fn node_dimension(world: &World, entity: Entity) -> Option<NodeDimension> {
    if !world.is_alive(entity) {
        return None;
    }
    if let Some(dimension) = world.get_component::<NodeDimension>(entity) {
        return Some(*dimension);
    }
    #[cfg(feature = "scripting")]
    if let Some(dimension) =
        acacia_scripting_core::script_commands::pending_node_dimension(world, entity)
    {
        return NodeDimension::from_u8(dimension);
    }
    None
}

/// Whether a direct parent/child edge between two node kinds satisfies the
/// hierarchy rules:
///
/// - a general node may parent, and hang off, a node of any kind; a 2D or 3D
///   child of a general node is a transform root;
/// - a 2D and a 3D node never parent each other.
///
/// [`InvalidDimensionEdgeKinds`] signals a violation. This is the kind-only core that the
/// UUID-keyed `validate_dimension_edge` (used by the loader/node_asset passes for
/// rich error reporting) and the marker-based runtime guards (clone, reparent)
/// share, so the rule lives in exactly one place.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
#[error("dimension hierarchy violation: {child:?} cannot be a child of {parent:?}")]
pub struct InvalidDimensionEdgeKinds {
    pub child: NodeDimension,
    pub parent: NodeDimension,
}

pub fn validate_dimension_edge_kinds(
    child: NodeDimension,
    parent: NodeDimension,
) -> Result<(), InvalidDimensionEdgeKinds> {
    let edge_ok =
        parent == NodeDimension::General || child == NodeDimension::General || parent == child;
    if edge_ok {
        Ok(())
    } else {
        Err(InvalidDimensionEdgeKinds { child, parent })
    }
}

pub fn loaded_node_id_for_root(world: &World, entity: Entity) -> Option<Uuid> {
    if !is_node_entity(world, entity) {
        return None;
    }

    let owner = world.get_component::<LoadedNodeOwner>(entity)?;
    let manager = world.get_resource::<LoadedNodeRegistry>()?;
    let loaded = manager.get_node(owner.0)?;
    loaded
        .root_entities
        .contains(&entity)
        .then_some(loaded.node_id)
}

pub(crate) fn with_removed_node_component_registry<T>(
    world: &mut World,
    f: impl FnOnce(&mut World, &NodeComponentRegistry) -> Result<T, NodeError>,
) -> Result<T, NodeError> {
    let registry = world
        .remove_resource::<NodeComponentRegistry>()
        .ok_or(NodeError::ComponentRegistryMissing)?;
    let result = catch_unwind(AssertUnwindSafe(|| f(world, &registry)));
    world.insert_resource(registry);

    match result {
        Ok(result) => result,
        Err(payload) => resume_unwind(payload),
    }
}
