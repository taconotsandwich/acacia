//! The lighting inputs a pass reads from the render graph.

use acacia_ecs::World;
use acacia_gpu::api::{BindGroup, Texture};
use acacia_light3d::EnvironmentLighting;
use acacia_render::{PassBuilder, RenderResources, VirtualResourceId};
use acacia_rhi::TextureViewDimension;

use super::{CLUSTER_BUFFERS, Environment, LightingGroup, LightingSources, LightingVariant, ShadowMaps};
use crate::contact_shadows::CONTACT_SHADOW_MASK;
use crate::light_buffer::LightBuffer3D;
use crate::shadow_feature::ShadowDepthPipelineRes;

/// The graph texture of the screen-space ambient occlusion.
const OCCLUSION: &str = "ao_blurred";

/// The lighting inputs a pass declared on the render graph: the clusters,
/// each shadow map the frame renders and the screen-space ambient occlusion.
#[derive(Clone, Debug, Default)]
pub struct LightingInputs {
    clusters: Option<[VirtualResourceId; 2]>,
    atlas: Option<VirtualResourceId>,
    cascades: Option<VirtualResourceId>,
    point_cubes: Option<VirtualResourceId>,
    spots: Option<VirtualResourceId>,
    occlusion: Option<VirtualResourceId>,
    contact_mask: Option<VirtualResourceId>,
    screen_reflections: Option<VirtualResourceId>,
    ssr_attempt: Option<std::sync::Arc<acacia_post::ssr_temporal::SsrAttempt>>,
}

impl LightingInputs {
    /// Read every lighting input the graph holds, which orders the pass
    /// after the passes that write them.
    pub fn read(b: &mut PassBuilder<'_>) -> Self {
        let clusters = CLUSTER_BUFFERS
            .iter()
            .all(|name| b.has_resource(name))
            .then(|| CLUSTER_BUFFERS.map(|name| b.read_buffer(name)));
        let mut read = |name: &str| b.has_resource(name).then(|| b.read(name));
        Self {
            clusters,
            atlas: read("shadow_atlas"),
            cascades: read("shadow_cascades"),
            point_cubes: read("shadow_point_cubes"),
            spots: read("shadow_spot_array"),
            occlusion: None,
            contact_mask: None,
            screen_reflections: None,
            ssr_attempt: None,
        }
    }

    /// [`Self::read`], and the screen-space ambient occlusion the graph
    /// holds, for a pass whose ambient light it darkens: one that draws
    /// every pixel of it, so the occlusion was computed from its surfaces.
    pub fn read_occluded(b: &mut PassBuilder<'_>) -> Self {
        let mut inputs = Self::read(b);
        inputs.occlusion = b.has_resource(OCCLUSION).then(|| b.read(OCCLUSION));
        inputs.contact_mask = b.has_resource(CONTACT_SHADOW_MASK).then(|| b.read(CONTACT_SHADOW_MASK));
        inputs
    }

    /// Opaque shading of the surfaces whose depth/normal SSR traced. Only
    /// downstream shading reads the result; geometry prepasses never do.
    pub fn read_opaque(
        b: &mut PassBuilder<'_>,
        attempt: Option<std::sync::Arc<acacia_post::ssr_temporal::SsrAttempt>>,
        owns_depth: bool,
    ) -> Self {
        let mut inputs = if owns_depth {
            Self::read_occluded(b)
        } else {
            Self::read(b)
        };
        if owns_depth && b.has_resource("ssr_result") {
            inputs.screen_reflections = Some(b.read("ssr_result"));
            inputs.ssr_attempt = attempt;
        }
        inputs
    }

    /// The lighting group of `variant` for this frame, binding the lights,
    /// the inputs read and the scene's environment.
    pub fn bind(&self, world: &World, res: &RenderResources<'_>, variant: LightingVariant) -> Option<BindGroup> {
        let Some(group) = world.get_resource::<LightingGroup>() else {
            tracing::warn!("lighting: LightingGroup missing");
            return None;
        };
        let Some(light_buffer) = world.get_resource::<LightBuffer3D>() else {
            tracing::warn!("lighting: LightBuffer3D missing");
            return None;
        };
        let lights = res.buffers.get(light_buffer.buffer).ok()?;
        let clusters = if let Some(cluster_ids) = self.clusters {
            match cluster_ids.map(|id| res.allocations.buffer(id, res.buffers)) {
                [Some(params), Some(clusters)] => Some([params, clusters]),
                _ => {
                    tracing::warn!("lighting: cluster buffers missing; binding empty clusters");
                    None
                }
            }
        } else {
            None
        };

        let shadow_pipeline = world.get_resource::<ShadowDepthPipelineRes>();
        let graph_texture = |id: Option<VirtualResourceId>| {
            let handle = res.allocations.texture_handle(id?)?;
            res.textures.texture(handle).ok()
        };
        let shadow_map = |id: Option<VirtualResourceId>| graph_texture(id.filter(|_| variant.shadowed()));
        let array_view = |texture: &Texture, dimension| {
            texture.create_view(&acacia_rhi::TextureViewDescriptor {
                label: Some("lighting_shadow_view".into()),
                dimension: Some(dimension),
                ..Default::default()
            })
        };
        let atlas = shadow_map(self.atlas).map(|texture| array_view(texture, TextureViewDimension::D2));
        let cascades = shadow_map(self.cascades).map(|texture| array_view(texture, TextureViewDimension::D2Array));
        let point_cubes =
            shadow_map(self.point_cubes).map(|texture| array_view(texture, TextureViewDimension::CubeArray));
        let spots = shadow_map(self.spots).map(|texture| array_view(texture, TextureViewDimension::D2Array));
        let occlusion = graph_texture(self.occlusion.filter(|_| variant.lit_by_environment())).map(|texture| {
            texture.create_view(&acacia_rhi::TextureViewDescriptor {
                label: Some("lighting_occlusion_view".into()),
                ..Default::default()
            })
        });
        let contact_mask = graph_texture(self.contact_mask.filter(|_| variant.lit_by_environment()))
            .map(|texture| array_view(texture, TextureViewDimension::D2));
        let uniforms = shadow_pipeline
            .as_deref()
            .filter(|_| atlas.is_some())
            .and_then(|pipeline| res.buffers.get(pipeline.shadow_uniform_buffer).ok());

        let screen_reflections = self
            .screen_reflections
            .filter(|_| variant.reflections())
            .and_then(|id| {
                let handle = res.allocations.texture_handle(id)?;
                if !self.ssr_attempt.as_ref()?.result_ready(handle) {
                    return None;
                }
                Some(array_view(res.textures.texture(handle).ok()?, TextureViewDimension::D2))
            });
        let sky = world.get_resource::<EnvironmentLighting>();
        let capture = world
            .get_resource::<acacia_render::camera::CurrentRenderCameraOutput>()
            .is_some_and(|output| output.capture);
        let reflections = world.get_resource::<crate::reflections::ReflectionLighting>();
        let reflections = reflections.as_deref().filter(|_| !capture);
        let sky_view = sky.as_deref().map(|sky| {
            sky.cube.texture.create_view(&acacia_rhi::TextureViewDescriptor {
                dimension: Some(TextureViewDimension::CubeArray),
                ..Default::default()
            })
        });
        let prefiltered = reflections
            .map(|lighting| (&lighting.atlas.view, &lighting.atlas.sampler))
            .or_else(|| sky_view.as_ref().zip(sky.as_deref().map(|sky| &sky.cube.sampler)));
        let environment = (sky.is_some() || reflections.is_some()).then_some(Environment {
            prefiltered,
            irradiance: sky.as_deref().map(|sky| &sky.sh),
            reflection_probes: reflections.map(|lighting| &lighting.table),
        });

        let profiles = world.get_resource::<crate::diffusion_profile::DiffusionProfileGpu>();
        let diffusion_profiles = profiles
            .as_deref()
            .and_then(|profiles| res.buffers.get(profiles.buffer).ok());
        let probe_volumes = world.get_resource::<crate::baked_indirect::BakedIndirectLighting>();
        let cloud_shadow = world.get_resource::<acacia_light3d::CloudShadowView>();
        let light_cookies = variant
            .cookies()
            .then(|| world.get_resource::<crate::light_cookies::LightCookies3D>())
            .flatten();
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
            occlusion: occlusion.as_ref(),
            atmosphere_transmittance: world
                .get_resource::<acacia_light3d::AtmosphereTransmittance>()
                .map(|value| *value)
                .unwrap_or_default(),
            contact_mask: contact_mask.as_ref(),
            diffusion_profiles,
            screen_reflections: screen_reflections.as_ref(),
            probe_volumes: probe_volumes.as_deref().map(|lighting| lighting.buffer()),
            cloud_shadow: cloud_shadow.as_deref(),
            cookie_atlas: light_cookies.as_deref().and_then(|c| c.atlas_view()),
            cookie_table: light_cookies.as_deref().and_then(|c| c.table_buffer()),
        };
        group
            .create_bind_group(res.gpu, res.bind_groups, variant, &sources)
            .map_err(|error| tracing::warn!("lighting: bind group creation failed: {error}"))
            .ok()
    }
}

/// The lighting groups one pass draws with, each variant's built once.
#[derive(Default)]
pub(crate) struct LightingGroups<'a> {
    inputs: Option<&'a LightingInputs>,
    groups: Vec<(LightingVariant, Option<BindGroup>)>,
}

impl<'a> LightingGroups<'a> {
    pub(crate) fn new(inputs: &'a LightingInputs) -> Self {
        Self {
            inputs: Some(inputs),
            groups: Vec::new(),
        }
    }

    /// The group of `variant`; `None` for a pass that reads no lighting, or
    /// when the group cannot be built.
    pub(crate) fn get(
        &mut self,
        world: &World,
        res: &RenderResources<'_>,
        variant: LightingVariant,
    ) -> Option<&BindGroup> {
        let index = match self.groups.iter().position(|(bound, _)| *bound == variant) {
            Some(index) => index,
            None => {
                let group = self.inputs.and_then(|inputs| inputs.bind(world, res, variant));
                self.groups.push((variant, group));
                self.groups.len() - 1
            }
        };
        self.groups[index].1.as_ref()
    }
}
