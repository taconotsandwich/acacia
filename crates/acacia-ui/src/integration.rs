use acacia_ecs::Resource;
use acacia_loader::AssetServer;
use acacia_ui_paint::{UiGpuBuffers, UiPipelineRes};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ResolvedUiImage {
    pub uv_min: [f32; 2],
    pub uv_max: [f32; 2],
}

pub struct UiImageResolveContext<'a> {
    pub gpu_buffers: &'a mut UiGpuBuffers,
    pub asset_server: &'a AssetServer,
    pub device: &'a wgpu::Device,
    pub queue: &'a wgpu::Queue,
    pub pipeline_res: &'a UiPipelineRes,
}

pub type UiImageResolver =
    fn(context: &mut UiImageResolveContext<'_>, key: &str) -> Option<ResolvedUiImage>;

#[derive(Default)]
pub struct UiImageResolvers {
    resolvers: Vec<UiImageResolver>,
}

impl Resource for UiImageResolvers {}

impl UiImageResolvers {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, resolver: UiImageResolver) {
        self.resolvers.push(resolver);
    }

    pub fn resolve(
        &self,
        context: &mut UiImageResolveContext<'_>,
        key: &str,
    ) -> Option<ResolvedUiImage> {
        self.resolvers
            .iter()
            .find_map(|resolver| resolver(context, key))
    }
}
