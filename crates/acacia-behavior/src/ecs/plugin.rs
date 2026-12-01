use acacia_app::{App, Plugin};

use super::BehaviorRuntimeSet;

pub struct BehaviorPlugin;

impl Plugin for BehaviorPlugin {
    fn build(&self, app: &mut App) {
        let component = app
            .world
            .register_clonable_component::<BehaviorRuntimeSet>("BehaviorRuntimeSet");
        app.world.register_clone_observer_once(component, |world, _, cloned| {
            world.remove_component::<BehaviorRuntimeSet>(cloned);
        });
        #[cfg(feature = "inspection")]
        let _ = std::hint::black_box(&crate::inspection::LINKED_BEHAVIOR_INSPECTION);
    }
}
