use acacia_ecs::World;
use acacia_scripting_core::ffi::world_ptr;

use crate::systems::guards::DeferredDispatchGuard;

pub(super) fn with_dispatch_scope<R>(
    world: &mut World,
    callback: impl FnOnce(&mut World) -> R,
) -> R {
    let world_ptr = world as *mut World;
    let world_address = world_ptr as usize;
    let bound_address = world_ptr::current_world_address();
    let world_guard = match bound_address {
        Some(bound_address) => {
            assert_eq!(
                bound_address, world_address,
                "managed lifecycle dispatch found a different bound world"
            );
            None
        }
        None => Some(
            world_ptr::enter_world_ptr(world_ptr)
                .expect("managed lifecycle dispatch could not enter its world context"),
        ),
    };
    let deferred_guard = DeferredDispatchGuard::enter(world);
    let result = callback(world);
    drop(deferred_guard);
    drop(world_guard);
    result
}
