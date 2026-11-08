use acacia_ecs::World;
use acacia_scripting_core::ffi::world_ptr;

use crate::systems::guards::DeferredDispatchGuard;

pub(super) fn with_dispatch_scope<R>(
    world: &mut World,
    callback: impl FnOnce(&mut World) -> R,
) -> R {
    let deferred = |world: &mut World| {
        let mut deferred_guard = DeferredDispatchGuard::enter(world);
        callback(deferred_guard.world())
    };
    match world_ptr::current_world_address() {
        Some(bound_address) => {
            assert_eq!(
                bound_address,
                std::ptr::from_mut(world) as usize,
                "managed lifecycle dispatch found a different bound world"
            );
            deferred(world)
        }
        None => world_ptr::enter_world(world, |scope| scope.with_mut(deferred))
            .expect("managed lifecycle dispatch could not enter its world context"),
    }
}
