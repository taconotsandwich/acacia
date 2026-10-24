use super::*;
use acacia_gpu::{
    TextureDescriptor, TextureDimension, TextureFormat, TextureHandle, TextureStore, TextureUsages,
};

#[derive(Default)]
pub(crate) struct LocalShadowMaps {
    pub(super) points: Option<TextureHandle>,
    pub(super) spots: Option<TextureHandle>,
    pub(super) point_resolution: u32,
    pub(super) spot_resolution: u32,
}

impl Resource for LocalShadowMaps {}

impl LocalShadowMaps {
    pub(super) fn ensure(
        &mut self,
        gpu: &GpuDevice,
        textures: &mut TextureStore,
        config: &ShadowConfig,
    ) {
        Self::resize(
            gpu,
            textures,
            &mut self.points,
            &mut self.point_resolution,
            point_cube_resolution(config),
            POINT_CUBE_ARRAY_LAYERS,
            "shadow_point_cubes",
        );
        Self::resize(
            gpu,
            textures,
            &mut self.spots,
            &mut self.spot_resolution,
            spot_array_resolution(config),
            MAX_SPOT_SHADOWS,
            "shadow_spot_array",
        );
    }

    fn resize(
        gpu: &GpuDevice,
        textures: &mut TextureStore,
        handle: &mut Option<TextureHandle>,
        previous_resolution: &mut u32,
        resolution: u32,
        layers: u32,
        label: &str,
    ) {
        if handle.is_some() && *previous_resolution == resolution {
            return;
        }
        if let Some(previous) = handle.take() {
            textures
                .release(previous)
                .expect("local shadow texture is owned by its maps");
        }
        *handle = Some(textures.create(
            gpu,
            &TextureDescriptor {
                label,
                size: acacia_gpu::Extent3d {
                    width: resolution,
                    height: resolution,
                    depth_or_array_layers: layers,
                },
                format: TextureFormat::Depth32Float,
                usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
                mip_level_count: 1,
                sample_count: 1,
                dimension: TextureDimension::D2,
            },
        ));
        *previous_resolution = resolution;
    }

    pub(super) fn import(&self, graph: &mut RenderGraph) -> bool {
        let (Some(points), Some(spots)) = (self.points, self.spots) else {
            return false;
        };
        graph.import_texture("shadow_point_cubes", points);
        graph.import_texture("shadow_spot_array", spots);
        true
    }
}
