use acacia_app::app::App;
use acacia_app::plugin::Plugin;
#[cfg(feature = "immediate")]
use acacia_ecs::Phase;

use crate::camera::CameraViewportProviders;
use crate::camera_source::CameraSourceProviders;
use crate::graph::RenderGraph;
#[cfg(feature = "immediate")]
use crate::immediate::{
    clear_immediate_draw_queue, prepare_immediate_draw_gpu, ImmediateDrawQueue,
};
use crate::settings::RenderPipelineSettings;
use crate::target_settings::RenderTargetSettings;

/// Plugin that inserts a `RenderGraph` resource and registers render
/// components with the World and serialization registry.
pub struct RenderCorePlugin;

impl Plugin for RenderCorePlugin {
    fn build(&self, app: &mut App) {
        app.register_settings::<RenderPipelineSettings>();
        app.add_resource(RenderGraph::new(0, 0));
        #[cfg(feature = "immediate")]
        {
            app.add_resource(ImmediateDrawQueue::new());
            prepare_immediate_draw_gpu(&mut app.world);
            app.schedule
                .add_exclusive_system(Phase::EarlyUpdate, prepare_immediate_draw_gpu);
            app.schedule.add_system_to_set(
                Phase::PostRender,
                "ClearImmediateDrawQueue",
                clear_immediate_draw_queue,
            );
        }
        if app
            .world
            .get_resource::<CameraViewportProviders>()
            .is_none()
        {
            app.add_resource(CameraViewportProviders::new());
        }
        if app.world.get_resource::<CameraSourceProviders>().is_none() {
            app.add_resource(CameraSourceProviders::new());
        }
        if app.world.get_resource::<RenderTargetSettings>().is_none() {
            app.add_resource(RenderTargetSettings::default());
        }
    }
}
