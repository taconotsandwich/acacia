use acacia_ecs::World;
use acacia_gpu::GpuDevice;
use acacia_render::camera::CurrentRenderCameraOutput;
use acacia_render::engine::NativeRenderFeature;
use acacia_render::feature::AcaciaRenderFeature;

use crate::pipeline_cache::PostPipelineKey;

use super::AcaciaVolumetricFeature;
use super::pipelines::{VolumetricClusterParamsPipeline, VolumetricIntegratePipeline, VolumetricScatterPipeline};
use super::resources::VolumetricShaderPackages;

impl AcaciaVolumetricFeature {
    pub(super) fn warm_pipelines(&self, world: &World) -> Result<(), acacia_render::PipelineWarmupError> {
        if !self.is_active()
            || !self.draws_in_output(world)
            || self.config.grid_size.min_element() == 0
            || world.get_resource::<CurrentRenderCameraOutput>().is_some_and(|output| {
                !output
                    .environment_effects
                    .contains(acacia_render::EnvironmentEffects::FOG)
            })
            || world.get_resource::<acacia_light3d::SceneLightBuffer>().is_none()
        {
            return Ok(());
        }
        let medium = world
            .get_resource::<acacia_render3d::VolumetricMedium>()
            .map(|medium| *medium)
            .unwrap_or_default();
        if medium.density <= 0.0 {
            return Ok(());
        }
        let Some(gpu) = world.get_resource::<GpuDevice>() else {
            return Ok(());
        };
        let clustered = world
            .get_resource::<acacia_render::CurrentPipelineWarmTarget>()
            .is_some_and(|target| target.reads("light_cluster_params"));
        let shaders = VolumetricShaderPackages::from_world(world);
        let scatter = shaders
            .scatter(clustered)
            .ok_or(acacia_render::PipelineWarmupError::MissingResource(
                "baked selected volumetric scatter shader package missing",
            ))?;
        let integrate = shaders
            .integrate
            .as_ref()
            .ok_or(acacia_render::PipelineWarmupError::MissingResource(
                "baked volumetric integrate shader package missing",
            ))?;
        let cluster_params = if clustered {
            Some(
                shaders
                    .cluster_params
                    .as_ref()
                    .ok_or(acacia_render::PipelineWarmupError::MissingResource(
                        "baked volumetric cluster-params shader package missing",
                    ))?,
            )
        } else {
            None
        };
        let key = PostPipelineKey::variant_only(gpu.supports_f16(), gpu.id());
        if let Some(package) = cluster_params {
            self.cluster_params
                .get_or_try_build(key, || VolumetricClusterParamsPipeline::build(&gpu, package))?;
        }
        let scatter_cell = if clustered {
            &self.scatter_clustered
        } else {
            &self.scatter
        };
        scatter_cell.get_or_try_build(key, || VolumetricScatterPipeline::build(&gpu, scatter, clustered))?;
        self.integrate
            .get_or_try_build(key, || VolumetricIntegratePipeline::build(&gpu, integrate))?;
        if world
            .get_resource::<acacia_render::CurrentPipelineWarmTarget>()
            .is_some_and(|target| {
                target
                    .pass("atmosphere_apply")
                    .is_some_and(|pass| pass.reads.iter().any(|name| name == "volumetric_volume"))
            })
        {
            crate::atmosphere_apply::warm_atmosphere_apply(world)?;
        }
        Ok(())
    }
}
