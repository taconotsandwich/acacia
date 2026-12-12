use acacia_app::{App, Plugin};

use super::BehaviorRuntimeSet;

pub struct BehaviorPlugin;

impl Plugin for BehaviorPlugin {
    fn build(&self, app: &mut App) {
        app.world.register_component::<BehaviorRuntimeSet>("BehaviorRuntimeSet");
        #[cfg(feature = "inspection")]
        acacia_inspection::register_provider(
            &mut app.world,
            acacia_inspection::InspectionProviderFactory(crate::inspection::behavior_inspection_provider),
        );
    }
}
