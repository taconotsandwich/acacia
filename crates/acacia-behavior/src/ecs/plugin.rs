use acacia_app::{App, Plugin};

use super::BehaviorRuntimeSet;

pub struct BehaviorPlugin;

impl Plugin for BehaviorPlugin {
    fn build(&self, app: &mut App) {
        app.world
            .register_clonable_component::<BehaviorRuntimeSet>("BehaviorRuntimeSet");
    }
}
