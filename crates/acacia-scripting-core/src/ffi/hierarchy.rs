use crate::error_buffer::set_last_error;
use crate::ffi::{access, world_ptr::with_world};
use crate::script_commands::{is_deferred, CoreCommand};
use crate::status::StatusCode;
use crate::types::FfiEntity;

fn entity_to_ffi(e: acacia_core::Entity) -> FfiEntity {
    access::ffi_entity(e)
}

/// Return the parent of `entity`, or `FfiEntity(0)` if it has no parent,
/// is dead, or no World is set.
#[no_mangle]
pub extern "C" fn acacia_entity_get_parent(entity: FfiEntity) -> FfiEntity {
    with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            return FfiEntity(0);
        }
        if is_deferred() {
            if let Some(parent) = crate::script_commands::overlay_get_parent(e) {
                return parent.map_or(FfiEntity(0), entity_to_ffi);
            }
        }
        match world.get_component::<acacia_ecs::hierarchy::Parent>(e) {
            Some(p) => entity_to_ffi(p.0),
            None => FfiEntity(0),
        }
    })
    .unwrap_or(FfiEntity(0))
}

/// Set `parent` as the parent of `child`.
///
/// Returns `StatusCode::Ok` on success, `StatusCode::EntityDead` if either
/// entity is dead, or `StatusCode::InvalidArgument` if child == parent.
#[no_mangle]
pub extern "C" fn acacia_entity_set_parent(child: FfiEntity, parent: FfiEntity) -> StatusCode {
    let c = acacia_core::Entity::from(child);
    let p = acacia_core::Entity::from(parent);
    if is_deferred() {
        match (access::is_alive(c), access::is_alive(p)) {
            (Ok(true), Ok(true)) if c != p => {
                // The dimension marker is authoritative: reject an edge that
                // would violate the strict v1 hierarchy rules before recording
                // the overlay or enqueueing the reparent.
                if access::set_parent_edge_allowed(c, p) == Some(false) {
                    set_last_error(
                        "cannot reparent a node under a parent of a different dimension",
                    );
                    return StatusCode::DimensionMismatch;
                }
                crate::script_commands::overlay_record_parent(c, Some(p));
                access::enqueue(CoreCommand::SetParent {
                    child: c,
                    parent: p,
                });
                return StatusCode::Ok;
            }
            (Ok(true), Ok(true)) => {
                set_last_error("entity cannot be its own parent");
                return StatusCode::InvalidArgument;
            }
            (Ok(false), _) | (_, Ok(false)) => {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            _ => {
                set_last_error("no world pointer set");
                return StatusCode::InternalError;
            }
        }
    }
    match access::set_parent(c, p) {
        StatusCode::Ok => StatusCode::Ok,
        StatusCode::EntityDead => {
            set_last_error("entity is not alive");
            StatusCode::EntityDead
        }
        StatusCode::InvalidArgument => {
            set_last_error("entity cannot be its own parent");
            StatusCode::InvalidArgument
        }
        StatusCode::DimensionMismatch => {
            set_last_error("cannot reparent a node under a parent of a different dimension");
            StatusCode::DimensionMismatch
        }
        StatusCode::InternalError => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
        status => status,
    }
}

/// Remove the parent of `child`, making it a root entity.
///
/// No-op (returns `Ok`) if the entity has no parent.
#[no_mangle]
pub extern "C" fn acacia_entity_remove_parent(child: FfiEntity) -> StatusCode {
    let c = acacia_core::Entity::from(child);
    if is_deferred() {
        match access::is_alive(c) {
            Ok(true) => {
                crate::script_commands::overlay_record_parent(c, None);
                access::enqueue(CoreCommand::RemoveParent(c));
                return StatusCode::Ok;
            }
            Ok(false) => {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            Err(_) => {
                set_last_error("no world pointer set");
                return StatusCode::InternalError;
            }
        }
    }
    match access::remove_parent(c) {
        StatusCode::Ok => StatusCode::Ok,
        StatusCode::EntityDead => {
            set_last_error("entity is not alive");
            StatusCode::EntityDead
        }
        StatusCode::InternalError => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
        status => status,
    }
}

/// Return the number of children of `entity`, or 0 if it has none, is dead,
/// or no World is set.
#[no_mangle]
pub extern "C" fn acacia_entity_get_child_count(entity: FfiEntity) -> i32 {
    with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            return 0;
        }
        match world.get_component::<acacia_ecs::hierarchy::Children>(e) {
            Some(c) => c.0.len() as i32,
            None => 0,
        }
    })
    .unwrap_or(0)
}

/// Return the child at `index` under `entity`, or `FfiEntity(0)` if the index
/// is out of range, the entity has no children, is dead, or no World is set.
#[no_mangle]
pub extern "C" fn acacia_entity_get_child(entity: FfiEntity, index: i32) -> FfiEntity {
    with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) || index < 0 {
            return FfiEntity(0);
        }
        match world.get_component::<acacia_ecs::hierarchy::Children>(e) {
            Some(c) => {
                let idx = index as usize;
                if idx < c.0.len() {
                    entity_to_ffi(c.0[idx])
                } else {
                    FfiEntity(0)
                }
            }
            None => FfiEntity(0),
        }
    })
    .unwrap_or(FfiEntity(0))
}

#[cfg(test)]
mod tests {
    use acacia_ecs::world::World;

    use super::*;
    use crate::ffi::entity::acacia_entity_create;
    use crate::ffi::world_ptr::{clear_world_ptr, set_world_ptr};

    fn setup() -> World {
        clear_world_ptr();
        let mut world = World::new();
        world.register_component::<acacia_ecs::hierarchy::Parent>("Parent");
        world.register_component::<acacia_ecs::hierarchy::Children>("Children");
        world.register_component::<acacia_ecs::disable::Disabled>("Disabled");
        world.register_component::<acacia_ecs::disable::DisabledByParent>("DisabledByParent");
        world
    }

    #[test]
    fn set_and_get_parent() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let parent = acacia_entity_create();
        let child = acacia_entity_create();

        let status = acacia_entity_set_parent(child, parent);
        assert_eq!(status, StatusCode::Ok);

        let got = acacia_entity_get_parent(child);
        assert_eq!(got, parent);

        clear_world_ptr();
    }

    #[test]
    fn get_parent_no_parent_returns_zero() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let got = acacia_entity_get_parent(entity);
        assert_eq!(got, FfiEntity(0));

        clear_world_ptr();
    }

    #[test]
    fn get_parent_dead_entity_returns_zero() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        crate::ffi::entity::acacia_entity_destroy(entity);
        let got = acacia_entity_get_parent(entity);
        assert_eq!(got, FfiEntity(0));

        clear_world_ptr();
    }

    #[test]
    fn set_parent_dead_child_returns_entity_dead() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let parent = acacia_entity_create();
        let child = acacia_entity_create();
        crate::ffi::entity::acacia_entity_destroy(child);

        let status = acacia_entity_set_parent(child, parent);
        assert_eq!(status, StatusCode::EntityDead);

        clear_world_ptr();
    }

    #[test]
    fn set_parent_dead_parent_returns_entity_dead() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let parent = acacia_entity_create();
        let child = acacia_entity_create();
        crate::ffi::entity::acacia_entity_destroy(parent);

        let status = acacia_entity_set_parent(child, parent);
        assert_eq!(status, StatusCode::EntityDead);

        clear_world_ptr();
    }

    #[test]
    fn set_parent_self_returns_invalid_argument() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let status = acacia_entity_set_parent(entity, entity);
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn remove_parent_success() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let parent = acacia_entity_create();
        let child = acacia_entity_create();
        acacia_entity_set_parent(child, parent);

        let status = acacia_entity_remove_parent(child);
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(acacia_entity_get_parent(child), FfiEntity(0));

        clear_world_ptr();
    }

    #[test]
    fn remove_parent_no_parent_returns_ok() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let status = acacia_entity_remove_parent(entity);
        assert_eq!(status, StatusCode::Ok);

        clear_world_ptr();
    }

    #[test]
    fn remove_parent_dead_entity_returns_entity_dead() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        crate::ffi::entity::acacia_entity_destroy(entity);

        let status = acacia_entity_remove_parent(entity);
        assert_eq!(status, StatusCode::EntityDead);

        clear_world_ptr();
    }

    #[test]
    fn get_child_count_with_children() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let parent = acacia_entity_create();
        let child_a = acacia_entity_create();
        let child_b = acacia_entity_create();
        acacia_entity_set_parent(child_a, parent);
        acacia_entity_set_parent(child_b, parent);

        assert_eq!(acacia_entity_get_child_count(parent), 2);

        clear_world_ptr();
    }

    #[test]
    fn get_child_count_no_children_returns_zero() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        assert_eq!(acacia_entity_get_child_count(entity), 0);

        clear_world_ptr();
    }

    #[test]
    fn get_child_count_dead_entity_returns_zero() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        crate::ffi::entity::acacia_entity_destroy(entity);
        assert_eq!(acacia_entity_get_child_count(entity), 0);

        clear_world_ptr();
    }

    #[test]
    fn get_child_valid_index() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let parent = acacia_entity_create();
        let child_a = acacia_entity_create();
        let child_b = acacia_entity_create();
        acacia_entity_set_parent(child_a, parent);
        acacia_entity_set_parent(child_b, parent);

        assert_eq!(acacia_entity_get_child(parent, 0), child_a);
        assert_eq!(acacia_entity_get_child(parent, 1), child_b);

        clear_world_ptr();
    }

    #[test]
    fn get_child_out_of_range_returns_zero() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let parent = acacia_entity_create();
        let child = acacia_entity_create();
        acacia_entity_set_parent(child, parent);

        assert_eq!(acacia_entity_get_child(parent, 1), FfiEntity(0));
        assert_eq!(acacia_entity_get_child(parent, -1), FfiEntity(0));

        clear_world_ptr();
    }

    #[test]
    fn get_child_no_children_returns_zero() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        assert_eq!(acacia_entity_get_child(entity, 0), FfiEntity(0));

        clear_world_ptr();
    }

    #[test]
    fn set_parent_no_world_returns_internal_error() {
        clear_world_ptr();
        let status = acacia_entity_set_parent(FfiEntity(1), FfiEntity(2));
        assert_eq!(status, StatusCode::InternalError);
    }

    #[test]
    fn remove_parent_no_world_returns_internal_error() {
        clear_world_ptr();
        let status = acacia_entity_remove_parent(FfiEntity(1));
        assert_eq!(status, StatusCode::InternalError);
    }

    #[test]
    fn get_parent_no_world_returns_zero() {
        clear_world_ptr();
        assert_eq!(acacia_entity_get_parent(FfiEntity(1)), FfiEntity(0));
    }

    #[test]
    fn get_child_count_no_world_returns_zero() {
        clear_world_ptr();
        assert_eq!(acacia_entity_get_child_count(FfiEntity(1)), 0);
    }

    #[test]
    fn get_child_no_world_returns_zero() {
        clear_world_ptr();
        assert_eq!(acacia_entity_get_child(FfiEntity(1), 0), FfiEntity(0));
    }

    #[test]
    fn deferred_parent_reads_pending_set_and_remove() {
        use crate::script_commands::{
            begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred, take_commands,
        };

        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let parent = acacia_entity_create();
        let child = acacia_entity_create();

        enter_deferred();
        begin_script_overlay();

        assert_eq!(acacia_entity_set_parent(child, parent), StatusCode::Ok);
        assert_eq!(acacia_entity_get_parent(child), parent);
        assert!(world
            .get_component::<acacia_ecs::hierarchy::Parent>(acacia_core::Entity::from(child))
            .is_none());

        assert_eq!(acacia_entity_remove_parent(child), StatusCode::Ok);
        assert_eq!(acacia_entity_get_parent(child), FfiEntity(0));

        end_script_overlay();
        exit_deferred();
        let _ = take_commands();
        clear_world_ptr();
    }

    // A test-local marker mirroring NodeDimension's wire codes, read back by an
    // installed dimension-lookup hook (avoids a dependency cycle on acacia-node).
    #[derive(Clone, Copy)]
    struct TestDim(u8);
    impl acacia_ecs::Component for TestDim {
        fn name() -> &'static str {
            "TestDimHierarchy"
        }
    }

    fn setup_marked() -> World {
        let mut world = setup();
        world.register_component::<TestDim>("TestDimHierarchy");
        crate::node_guard::install_dimension_lookup(|world, entity| {
            if !world.is_alive(entity) {
                return None;
            }
            world.get_component::<TestDim>(entity).map(|d| d.0)
        });
        world
    }

    fn spawn_dim(world: &mut World, dim: u8) -> FfiEntity {
        let e = world.spawn();
        world.add_component(e, TestDim(dim));
        FfiEntity::from(e)
    }

    fn parent_of(world: &World, child: FfiEntity) -> Option<acacia_core::Entity> {
        world
            .get_component::<acacia_ecs::hierarchy::Parent>(acacia_core::Entity::from(child))
            .map(|p| p.0)
    }

    /// Immediate set_parent: a 3D child under a 2D parent is rejected with
    /// DimensionMismatch and no edge is wired.
    #[test]
    fn immediate_set_parent_mismatched_dimensions_rejected() {
        let mut world = setup_marked();
        set_world_ptr(&mut world as *mut World);

        let parent = spawn_dim(&mut world, crate::node_guard::DIMENSION_2D);
        let child = spawn_dim(&mut world, crate::node_guard::DIMENSION_3D);

        assert_eq!(
            acacia_entity_set_parent(child, parent),
            StatusCode::DimensionMismatch
        );
        clear_world_ptr();
        assert!(parent_of(&world, child).is_none(), "no edge must be wired");
    }

    /// Immediate set_parent: a dimensional child under a general parent is
    /// rejected (general parents accept only general children).
    #[test]
    fn immediate_set_parent_dimensional_under_general_rejected() {
        let mut world = setup_marked();
        set_world_ptr(&mut world as *mut World);

        let parent = spawn_dim(&mut world, crate::node_guard::DIMENSION_GENERAL);
        let child = spawn_dim(&mut world, crate::node_guard::DIMENSION_3D);

        assert_eq!(
            acacia_entity_set_parent(child, parent),
            StatusCode::DimensionMismatch
        );
        clear_world_ptr();
        assert!(parent_of(&world, child).is_none());
    }

    /// Immediate set_parent happy paths: same-dimension, and general-under-3D.
    #[test]
    fn immediate_set_parent_valid_edges_allowed() {
        let mut world = setup_marked();
        set_world_ptr(&mut world as *mut World);

        let d3_parent = spawn_dim(&mut world, crate::node_guard::DIMENSION_3D);
        let d3_child = spawn_dim(&mut world, crate::node_guard::DIMENSION_3D);
        assert_eq!(
            acacia_entity_set_parent(d3_child, d3_parent),
            StatusCode::Ok
        );

        let general_child = spawn_dim(&mut world, crate::node_guard::DIMENSION_GENERAL);
        assert_eq!(
            acacia_entity_set_parent(general_child, d3_parent),
            StatusCode::Ok
        );

        clear_world_ptr();
        assert_eq!(
            parent_of(&world, d3_child),
            Some(acacia_core::Entity::from(d3_parent))
        );
        assert_eq!(
            parent_of(&world, general_child),
            Some(acacia_core::Entity::from(d3_parent))
        );
    }

    /// Deferred set_parent rejects a mismatched edge up front and enqueues nothing.
    #[test]
    fn deferred_set_parent_mismatched_dimensions_rejected() {
        use crate::script_commands::{
            begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred, take_commands,
        };

        let mut world = setup_marked();
        set_world_ptr(&mut world as *mut World);

        let parent = spawn_dim(&mut world, crate::node_guard::DIMENSION_2D);
        let child = spawn_dim(&mut world, crate::node_guard::DIMENSION_3D);

        enter_deferred();
        begin_script_overlay();

        assert_eq!(
            acacia_entity_set_parent(child, parent),
            StatusCode::DimensionMismatch
        );
        assert_eq!(
            acacia_entity_get_parent(child),
            FfiEntity(0),
            "no overlay parent recorded for a rejected edge"
        );

        end_script_overlay();
        exit_deferred();
        assert!(
            take_commands().is_empty(),
            "a rejected deferred set_parent must not enqueue"
        );
        clear_world_ptr();
    }
}
