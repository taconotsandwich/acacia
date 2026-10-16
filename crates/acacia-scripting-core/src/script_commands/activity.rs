//! Script hosts that settle `OnEnable` / `OnDisable` where a deferred
//! `SetActive` lands.
//!
//! A host registers an observer so the transitions a node toggle causes fire
//! at the flush that applies it, in the same frame. Observers run inside the
//! apply loop, so commands their callbacks queue apply later in the same drain.

use alloc::sync::Arc;
use alloc::vec::Vec;

use acacia_core::Entity;
use acacia_ecs::{Resource, World};

type ActivityObserver = Arc<dyn Fn(&mut World, Entity) + Send + Sync>;

#[derive(Default)]
struct ActivityObservers(Vec<ActivityObserver>);

impl Resource for ActivityObservers {}

/// Run `observer` after a deferred `SetActive` changes whether `root` is active
/// in the hierarchy, with that root. The subtree under it changed with it.
pub fn register_activity_observer(
    world: &mut World,
    observer: impl Fn(&mut World, Entity) + Send + Sync + 'static,
) {
    if world.get_resource::<ActivityObservers>().is_none() {
        world.insert_resource(ActivityObservers::default());
    }
    world
        .get_resource_mut::<ActivityObservers>()
        .expect("ActivityObservers was just ensured present")
        .0
        .push(Arc::new(observer));
}

/// Apply `SetActive` to `entity` and notify the observers when its activity in
/// the hierarchy changed.
pub(super) fn set_active(world: &mut World, entity: Entity, active: bool) {
    let was = world.is_active_in_hierarchy(entity);
    world.set_active(entity, active);
    if world.is_active_in_hierarchy(entity) == was {
        return;
    }
    let Some(observers) = world
        .get_resource::<ActivityObservers>()
        .map(|observers| observers.0.clone())
    else {
        return;
    };
    for observer in observers {
        observer(world, entity);
    }
}
