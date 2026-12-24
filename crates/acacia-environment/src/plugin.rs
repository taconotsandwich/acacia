use acacia_app::{App, Plugin};
use acacia_node::NodeComponentRegistry;

use crate::node_descriptor::{
    register_atmosphere_descriptor, register_clouds_descriptor, register_sky_cubemap_descriptor,
};
use crate::{Atmosphere, SkyCubemap, VolumetricClouds, VolumetricFog};

/// Registers the environment components with the world and, when the app
/// loads nodes, their authoring descriptors. With the renderer behind it,
/// it also hands the scene's cubemap sky to the renderer before each frame
/// renders, builds the atmosphere's lookup tables in the frame graph of each
/// pipeline that draws a sky, then captures the sky the scene is lit by
/// there, and builds the sky-view table in the graph of each view that draws
/// one.
pub struct EnvironmentPlugin;

impl Plugin for EnvironmentPlugin {
    fn build(&self, app: &mut App) {
        app.world.register_component::<Atmosphere>("Atmosphere");
        crate::zone_overrides::ZoneOverrides::register(&mut app.world);
        app.world.register_component::<VolumetricFog>("VolumetricFog");
        app.world.register_component::<SkyCubemap>("SkyCubemap");
        app.world.register_component::<VolumetricClouds>("VolumetricClouds");
        if let Some(mut registry) = app.world.get_resource_mut::<NodeComponentRegistry>() {
            register_atmosphere_descriptor(&mut registry);
            register_sky_cubemap_descriptor(&mut registry);
            register_clouds_descriptor(&mut registry);
            crate::node_descriptor::register_fog_descriptor(&mut registry);
        }
        #[cfg(feature = "runtime-render")]
        {
            use std::sync::Arc;

            use acacia_render::RenderOutputPreparers;
            use acacia_render3d::{AuthoredSkyCubemap, EnvironmentPasses};

            use crate::atmosphere_luts::{AtmosphereLuts, AtmospherePasses, prepare_atmosphere_luts, prepare_sky_view};
            use crate::environment_capture::{EnvironmentCapture, prepare_environment_capture};

            app.add_resource(AtmosphereLuts::default());
            app.add_resource(acacia_render3d::VolumetricMedium::default());
            app.add_system(acacia_ecs::Phase::PreRender, crate::fog_render::prepare_fog);
            app.add_resource(EnvironmentPasses(Arc::new(AtmospherePasses)));
            app.schedule.add_exclusive_system_to_set(
                acacia_ecs::Phase::PreRender,
                "PrepareAtmosphereLuts",
                prepare_atmosphere_luts,
            );
            app.add_resource(crate::cloud_noise_upload::CloudNoiseState::default());
            app.add_resource(crate::cloud_render::CloudRender::default());
            app.add_resource(crate::cloud_shadows::CloudShadows::default());
            app.schedule.add_exclusive_system_to_set(
                acacia_ecs::Phase::PreRender,
                "PrepareCloudSun",
                crate::cloud_shadows::prepare_sun,
            );
            app.schedule
                .configure_set_order(acacia_ecs::Phase::PreRender, "PrepareZones", "PrepareAtmosphereLuts");
            app.schedule.configure_set_order(
                acacia_ecs::Phase::PreRender,
                "PrepareAtmosphereLuts",
                "PrepareEnvironmentCapture",
            );
            app.schedule
                .configure_set_order(acacia_ecs::Phase::PreRender, "PrepareZones", "PrepareCloudSun");
            app.schedule
                .configure_set_order(acacia_ecs::Phase::PreRender, "PrepareCloudSun", "PrepareLights");
            app.add_system(
                acacia_ecs::Phase::PreRender,
                crate::cloud_noise_upload::prepare_cloud_noise,
            );

            // Exclusive, so it runs after the tables' system in the phase.
            app.add_resource(EnvironmentCapture::default());
            app.schedule.add_exclusive_system_to_set(
                acacia_ecs::Phase::PreRender,
                "PrepareEnvironmentCapture",
                prepare_environment_capture,
            );
            let mut preparers = app.world.remove_resource::<RenderOutputPreparers>().unwrap_or_default();
            preparers.register(&[], crate::atmosphere_luts::prepare_atmosphere_lighting);
            preparers.register(&[], crate::cloud_shadows::prepare_view);
            preparers.register(&["acacia::sky"], prepare_sky_view);
            preparers.register(&["acacia::sky"], crate::cloud_render::prepare);
            app.world.insert_resource(preparers);

            if app.world.get_resource::<AuthoredSkyCubemap>().is_none() {
                app.world.insert_resource(AuthoredSkyCubemap::default());
            }
            app.add_system(
                acacia_ecs::Phase::PreRender,
                crate::sky_cubemap_render::author_sky_cubemap,
            );
        }
    }
}

#[cfg(test)]
#[path = "tests/plugin/mod.rs"]
mod tests;
