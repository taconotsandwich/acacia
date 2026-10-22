//! The lighting inputs a pass reads from the render graph.

use acacia_ecs::World;
use acacia_gpu::api::{BindGroup, Texture, TextureViewDimension};
use acacia_light3d::{IblBrdfLut, IblDiffuseIrradiance, IblPrefilteredEnv};
use acacia_render::{PassBuilder, RenderResources};
use acacia_render3d::skybox::Skybox;

use super::{
    Environment, LightingGroup, LightingSources, LightingVariant, ShadowMaps, CLUSTER_BUFFERS,
};
use crate::light_buffer::LightBuffer3D;
use crate::shadow_feature::ShadowDepthPipelineRes;

/// The lighting inputs a pass declared on the render graph: the clusters
/// and each shadow map the frame renders.
#[derive(Clone, Copy, Debug, Default)]
pub struct LightingInputs {
    clusters: bool,
    atlas: bool,
    cascades: bool,
    point_cubes: bool,
    spots: bool,
}

impl LightingInputs {
    /// Read every lighting input the graph holds, which orders the pass
    /// after the passes that write them.
    pub fn read(b: &mut PassBuilder<'_>) -> Self {
        let clusters = CLUSTER_BUFFERS.iter().all(|name| b.has_resource(name));
        if clusters {
            for name in CLUSTER_BUFFERS {
                b.read_buffer(name);
            }
        }
        let mut read = |name: &str| {
            let present = b.has_resource(name);
            if present {
                b.read(name);
            }
            present
        };
        Self {
            clusters,
            atlas: read("shadow_atlas"),
            cascades: read("shadow_cascades"),
            point_cubes: read("shadow_point_cubes"),
            spots: read("shadow_spot_array"),
        }
    }

    /// Whether the frame clusters its lights.
    pub fn clusters(&self) -> bool {
        self.clusters
    }

    /// The lighting group of `variant` for this frame, binding the lights,
    /// the inputs read and the scene's environment.
    pub fn bind(
        &self,
        world: &World,
        res: &RenderResources<'_>,
        variant: LightingVariant,
    ) -> Option<BindGroup> {
        let Some(group) = world.get_resource::<LightingGroup>() else {
            tracing::warn!("lighting: LightingGroup missing");
            return None;
        };
        let Some(light_buffer) = world.get_resource::<LightBuffer3D>() else {
            tracing::warn!("lighting: LightBuffer3D missing");
            return None;
        };
        let lights = res.buffers.get(light_buffer.buffer).ok()?;
        let graph_buffer = |name: &str| {
            let id = *res.resource_names.get(name)?;
            let handle = res.allocations.buffer_handle(id)?;
            res.buffers.get(handle).ok()
        };
        let clusters = if self.clusters {
            match CLUSTER_BUFFERS.map(graph_buffer) {
                [Some(params), Some(clusters), Some(indices)] => Some([params, clusters, indices]),
                _ => {
                    tracing::warn!("lighting: cluster buffers missing; binding empty clusters");
                    None
                }
            }
        } else {
            None
        };

        let shadow_pipeline = world.get_resource::<ShadowDepthPipelineRes>();
        let graph_texture = |present: bool, name: &str| {
            if !present || !variant.shadowed() {
                return None;
            }
            let id = *res.resource_names.get(name)?;
            let handle = res.allocations.texture_handle(id)?;
            res.textures.texture(handle).ok()
        };
        let array_view = |texture: &Texture, dimension| {
            texture.create_view(&acacia_gpu::api::TextureViewDescriptor {
                label: Some("lighting_shadow_view"),
                dimension: Some(dimension),
                ..Default::default()
            })
        };
        let atlas = graph_texture(self.atlas, "shadow_atlas")
            .map(|texture| array_view(texture, TextureViewDimension::D2));
        let cascades = graph_texture(self.cascades, "shadow_cascades")
            .map(|texture| array_view(texture, TextureViewDimension::D2Array));
        let point_cubes = graph_texture(self.point_cubes, "shadow_point_cubes")
            .map(|texture| array_view(texture, TextureViewDimension::CubeArray));
        let spots = graph_texture(self.spots, "shadow_spot_array")
            .map(|texture| array_view(texture, TextureViewDimension::D2Array));
        let uniforms = shadow_pipeline
            .as_deref()
            .filter(|_| atlas.is_some())
            .and_then(|pipeline| res.buffers.get(pipeline.shadow_uniform_buffer).ok());

        let prefiltered = world.get_resource::<IblPrefilteredEnv>();
        let brdf_lut = world.get_resource::<IblBrdfLut>();
        let irradiance = world.get_resource::<IblDiffuseIrradiance>();
        let intensity = world
            .get_resource::<Skybox>()
            .map_or(1.0, |skybox| skybox.intensity);
        let environment = match (
            prefiltered.as_deref(),
            brdf_lut.as_deref(),
            irradiance.as_deref(),
        ) {
            (Some(prefiltered), Some(brdf_lut), Some(irradiance)) => Some(Environment {
                prefiltered,
                brdf_lut,
                irradiance,
                intensity,
            }),
            _ => None,
        };

        let sources = LightingSources {
            lights,
            clusters,
            shadows: ShadowMaps {
                uniforms,
                atlas: atlas.as_ref(),
                cascades: cascades.as_ref(),
                point_cubes: point_cubes.as_ref(),
                spots: spots.as_ref(),
            },
            environment,
        };
        group
            .create_bind_group(res.gpu, res.bind_groups, variant, &sources)
            .map_err(|error| tracing::warn!("lighting: bind group creation failed: {error}"))
            .ok()
    }
}
