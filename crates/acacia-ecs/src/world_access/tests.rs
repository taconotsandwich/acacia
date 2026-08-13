use super::*;

#[cfg(debug_assertions)]
struct DebugAccessGuard;

#[cfg(debug_assertions)]
impl Drop for DebugAccessGuard {
    fn drop(&mut self) {
        clear_debug_access();
    }
}

#[cfg(debug_assertions)]
#[test]
#[should_panic(expected = "did not declare entity allocator write access")]
fn reserve_entity_requires_declared_allocator_write_access() {
    let mut world = World::new();
    let access = Access::new();
    set_debug_access(&access);
    let _guard = DebugAccessGuard;
    // SAFETY: this test keeps the capability on this thread and does not
    // access `world` before the capability's final use.
    let cell = unsafe { WorldAccess::from_world(&mut world) };
    let _ = unsafe { cell.reserve_entity() };
}

#[cfg(debug_assertions)]
#[test]
fn reserve_entity_allows_declared_allocator_write_access() {
    let mut world = World::new();
    let mut access = Access::new();
    access.add_entity_allocator_write();
    access.add_world_structural_allocation_write();
    set_debug_access(&access);
    let _guard = DebugAccessGuard;
    // SAFETY: this test keeps the capability on this thread and does not
    // access `world` before the capability's final use.
    let cell = unsafe { WorldAccess::from_world(&mut world) };
    let entity = unsafe { cell.reserve_entity() };
    assert!(world.is_alive(entity));
}

#[cfg(debug_assertions)]
#[test]
#[should_panic(expected = "did not declare world structural allocation write access")]
fn reserve_entity_requires_declared_structural_allocation_write_access() {
    let mut world = World::new();
    let mut access = Access::new();
    access.add_entity_allocator_write();
    set_debug_access(&access);
    let _guard = DebugAccessGuard;
    // SAFETY: this test keeps the capability on this thread and does not
    // access `world` before the capability's final use.
    let cell = unsafe { WorldAccess::from_world(&mut world) };
    let _ = unsafe { cell.reserve_entity() };
}

#[test]
fn get_component_projects_typed_storage() {
    #[derive(Debug, PartialEq)]
    struct Position(i32);
    impl crate::Component for Position {
        fn name() -> &'static str {
            "Position"
        }
    }

    let mut world = World::new();
    let entity = world.spawn();
    world.insert(entity, Position(7));

    #[cfg(debug_assertions)]
    let mut access = Access::new();
    #[cfg(debug_assertions)]
    access.add_component_read(ComponentTypeId::of::<Position>());
    #[cfg(debug_assertions)]
    set_debug_access(&access);
    #[cfg(debug_assertions)]
    let _guard = DebugAccessGuard;

    // SAFETY: this test keeps the capability on this thread and does not
    // access `world` before the capability's final use.
    let cell = unsafe { WorldAccess::from_world(&mut world) };
    assert_eq!(
        unsafe { cell.get_component::<Position>(entity) },
        Some(&Position(7))
    );
}

#[test]
fn get_component_ptr_mut_projects_mutable_storage() {
    #[derive(Debug, PartialEq)]
    struct Position(i32);
    impl crate::Component for Position {
        fn name() -> &'static str {
            "Position"
        }
    }

    let mut world = World::new();
    let entity = world.spawn();
    world.insert(entity, Position(7));

    #[cfg(debug_assertions)]
    let mut access = Access::new();
    #[cfg(debug_assertions)]
    access.add_component_write(ComponentTypeId::of::<Position>());
    #[cfg(debug_assertions)]
    set_debug_access(&access);
    #[cfg(debug_assertions)]
    let _guard = DebugAccessGuard;

    // SAFETY: this test keeps the capability on this thread and does not
    // access `world` before the capability's final use.
    let cell = unsafe { WorldAccess::from_world(&mut world) };
    let ptr = unsafe {
        cell.get_component_ptr_mut_by_id(entity, ComponentTypeId::of::<Position>())
            .expect("position must exist")
            .cast::<Position>()
    };
    unsafe { (*ptr).0 = 9 };
    assert_eq!(world.get::<Position>(entity), Some(&Position(9)));
}
