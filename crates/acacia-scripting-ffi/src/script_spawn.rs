use alloc::format;
use alloc::string::ToString;
use alloc::vec::Vec;

use acacia_core::__private::collections::HashMap;
use acacia_core::{AssetId, Entity};
use acacia_ecs::{World, WorldAccess};
use acacia_loader::HandleState;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::script_commands::{self, CoreCommand, WorldCommand};
use acacia_scripting_core::spawn::SpawnOptions;
use uuid::Uuid;

use acacia_node::{NodeComponentRegistry, NodeDimension, NodeFile, NodeInstantiationOptions};

mod placement;

/// Resolve the host's loaded handle into owned spawn data.
pub fn loaded_node_asset(handle: u64) -> Result<(AssetId, NodeFile), StatusCode> {
    let asset = acacia_scripting_core::assets::asset_handles()
        .get(&handle)
        .ok_or_else(|| failure(StatusCode::InvalidHandle, "invalid node asset handle"))?;
    let typed = asset
        .handle()
        .typed::<acacia_node::NodeAsset>()
        .ok_or_else(|| failure(StatusCode::InvalidHandle, "handle is not a NodeAsset"))?;
    match typed.state() {
        HandleState::Loaded => {}
        HandleState::Failed => {
            return Err(failure(
                StatusCode::InvalidHandle,
                &typed
                    .error()
                    .map(|e| e.to_string())
                    .unwrap_or_else(|| "node asset load failed".into()),
            ));
        }
        _ => return Err(failure(StatusCode::NotReady, "node asset is not loaded")),
    }
    typed
        .get()
        .map(|asset| (typed.id(), asset.0.clone()))
        .ok_or_else(|| failure(StatusCode::NotReady, "node asset data is missing"))
}

/// Reserve a loaded asset's complete hierarchy on the host command queue.
/// Component storage becomes available at the callback's flush barrier.
pub fn enqueue_node_asset(
    world: &World,
    handle: u64,
    options: SpawnOptions,
) -> Result<Entity, StatusCode> {
    let (asset_id, file) = loaded_node_asset(handle)?;
    enqueue_node_file(world, asset_id, file, options)
}

/// Enqueue owned asset data using the same materializer as ordinary node loading.
pub fn enqueue_node_file(
    world: &World,
    asset_id: AssetId,
    file: NodeFile,
    options: SpawnOptions,
) -> Result<Entity, StatusCode> {
    if !script_commands::is_deferred_for(world) {
        return Err(failure(
            StatusCode::InvalidArgument,
            "node spawning requires a deferred world scope",
        ));
    }
    if world.get_resource::<NodeComponentRegistry>().is_none() {
        return Err(failure(
            StatusCode::InternalError,
            "NodeComponentRegistry not found",
        ));
    }
    if let Some(mut hooks) =
        WorldAccess::from_shared(world).get_resource_mut::<acacia_ecs::node_guard::NodeGuardHooks>()
    {
        hooks.pending_dimension_lookup = Some(script_commands::pending_node_dimension);
    }
    let dimension = acacia_node::node_file_root_dimension(&file)
        .map_err(|e| failure(StatusCode::InvalidArgument, &e.to_string()))?;
    validate_parent(world, options.parent, dimension)?;
    placement::root_placement(&file, options, None)?;
    let root_id = file
        .nodes
        .iter()
        .find(|node| node.parent.is_none())
        .expect("validated root")
        .id;
    let access = WorldAccess::from_shared(world);
    let targets: HashMap<Uuid, Entity> = file
        .nodes
        .iter()
        .map(|node| (node.id, access.reserve_entity()))
        .collect();
    let root = targets[&root_id];
    let mut reservations = SpawnReservations {
        access,
        entities: targets.values().copied().collect(),
        queued: false,
    };
    let command = WorldCommand::new(reservations.entities.clone(), move |world| {
        apply_spawn(world, asset_id, &file, options, dimension, &targets)
    })
    .with_node_dimension(root, dimension.as_u8());
    script_commands::push_command(CoreCommand::World(command));
    reservations.queued = true;
    Ok(root)
}

struct SpawnReservations<'w> {
    access: WorldAccess<'w>,
    entities: Vec<Entity>,
    queued: bool,
}

impl Drop for SpawnReservations<'_> {
    fn drop(&mut self) {
        if !self.queued {
            for &entity in &self.entities {
                self.access.release_reserved_entity(entity);
            }
        }
    }
}

fn validate_parent(
    world: &World,
    parent: Option<Entity>,
    dimension: NodeDimension,
) -> Result<(), StatusCode> {
    let Some(parent) = parent else { return Ok(()) };
    if !world.is_alive(parent) {
        return Err(failure(StatusCode::EntityDead, "spawn parent is not alive"));
    }
    let parent_dimension = acacia_node::node_dimension(world, parent)
        .ok_or_else(|| failure(StatusCode::InvalidArgument, "spawn parent is not a node"))?;
    acacia_node::validate_dimension_edge_kinds(dimension, parent_dimension).map_err(|_| {
        failure(
            StatusCode::DimensionMismatch,
            "spawn parent has an incompatible dimension",
        )
    })
}

fn apply_spawn(
    world: &mut World,
    asset_id: AssetId,
    file: &NodeFile,
    options: SpawnOptions,
    dimension: NodeDimension,
    targets: &HashMap<Uuid, Entity>,
) -> StatusCode {
    if let Err(status) = validate_parent(world, options.parent, dimension) {
        return status;
    }
    #[cfg(feature = "dimension-2d")]
    world.propagate_transforms_2d();
    #[cfg(feature = "dimension-3d")]
    world.propagate_transforms_3d();
    let root_placement = match placement::root_placement(file, options, Some(world)) {
        Ok(placement) => placement,
        Err(status) => return status,
    };
    let Some(registry) = world.remove_resource::<NodeComponentRegistry>() else {
        return failure(StatusCode::InternalError, "NodeComponentRegistry not found");
    };
    let result = std::panic::catch_unwind(core::panic::AssertUnwindSafe(|| {
        let instance = acacia_node::instantiate_node_file_with_sources(
            world,
            &registry,
            file,
            NodeInstantiationOptions {
                asset_id: Some(asset_id),
                root_placement,
                targets: Some(targets),
                ..Default::default()
            },
        )?;
        let root = instance.load.root_entities[0];
        if let Some(parent) = options.parent {
            world.set_parent(root, parent);
        }
        acacia_node::mark_node_entities(world, &instance.load.all_entities);
        world.propagate_active_hierarchy();
        #[cfg(feature = "dimension-2d")]
        world.propagate_transforms_2d();
        #[cfg(feature = "dimension-3d")]
        world.propagate_transforms_3d();
        Ok::<_, acacia_node::NodeError>(())
    }));
    world.insert_resource(registry);
    let status = match result {
        Ok(Ok(())) => return StatusCode::Ok,
        Ok(Err(error)) => failure(
            StatusCode::InvalidArgument,
            &format!("node asset spawn failed: {error}"),
        ),
        Err(_) => failure(StatusCode::InternalError, "node asset spawn panicked"),
    };
    // Materializers may fail after allocating component storage. Retire only
    // identities owned by this request, including on panic.
    let entities: Vec<_> = targets.values().copied().collect();
    for entity in entities {
        if world.is_reserved_entity(entity) {
            world.release_reserved_entity(entity);
        } else if world.is_alive(entity) {
            world.despawn(entity);
        }
    }
    status
}

fn failure(status: StatusCode, message: &str) -> StatusCode {
    set_last_error(message);
    status
}
