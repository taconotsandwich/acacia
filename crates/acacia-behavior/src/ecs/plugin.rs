use acacia_app::{App, Plugin};

use super::BehaviorRuntimeSet;
use crate::engine::NativeTaskSet;

pub struct BehaviorPlugin;

impl Plugin for BehaviorPlugin {
    fn build(&self, app: &mut App) {
        app.world.register_component::<BehaviorRuntimeSet>("BehaviorRuntimeSet");
        app.world.insert_resource(NativeTaskSet::default());
        #[cfg(feature = "native-scripts")]
        app.world.insert_resource(crate::engine::BehaviorSeam::hosted());
        #[cfg(feature = "inspection")]
        acacia_inspection::register_provider(
            &mut app.world,
            acacia_inspection::InspectionProviderFactory(crate::inspection::behavior_inspection_provider),
        );
    }
}
