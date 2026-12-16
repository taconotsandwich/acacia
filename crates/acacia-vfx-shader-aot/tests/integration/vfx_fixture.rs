use acacia_app::{App, DefaultPlugins, FrameExecution};
use acacia_ecs::{Entity, WorldTransform3D};
use acacia_gpu::{GpuDevice, TextureStore};
use acacia_material::{LitPlugin, PbrPlugin, UnlitPlugin};
use acacia_render::{
    AcaciaRenderPipeline, CameraClearMode, FrameTarget, FrameTargetDescriptor, RenderTargetSettings, ScreenSize,
};
use acacia_render3d::{Camera3D, RenderPlugin3D};
use acacia_rhi::TextureUsages;
use acacia_shader::ShaderVariantCache;
use acacia_shader_groups::ShaderRegistry;
use acacia_shader_test_support::{SIZE, shader_backend};

pub(super) enum Pixel {
    Reddish,
}

impl Pixel {
    pub(super) fn matches(self, got: [u8; 4]) -> bool {
        match self {
            Self::Reddish => {
                got[3] == 255
                    && got[0] >= 96
                    && (0..3)
                        .filter(|&other| other != 0)
                        .all(|other| u16::from(got[0]) >= u16::from(got[other]) + 64)
            }
        }
    }
}

pub(super) fn bare_vfx_app(gpu: &GpuDevice) -> (App, FrameTarget, Entity) {
    let mut registry = ShaderRegistry::default();
    acacia_rendering_shader_aot::register(&mut registry);
    acacia_post_shader_aot::register(&mut registry);
    acacia_rendering3d_shader_aot::register(&mut registry);
    acacia_vfx_shader_aot::register(&mut registry);
    let shaders = acacia_shader_test_support::shared_library(&registry, shader_backend(gpu));
    let mut app = App::new();
    app.add_plugins(DefaultPlugins);
    app.add_resource(ShaderVariantCache::new(shaders));
    acacia_gpu::GpuPlugin::insert_device(&mut app, gpu.clone());
    app.add_plugin(RenderPlugin3D);
    app.add_resource(RenderTargetSettings {
        sample_count: 1,
        ..Default::default()
    });
    acacia_post::install_fullscreen_pipelines(&mut app.world);
    app.add_plugin(UnlitPlugin);
    app.add_plugin(LitPlugin);
    app.add_plugin(PbrPlugin);
    app.add_plugin(acacia_line::LinePlugin);
    app.add_resource(ScreenSize {
        width: SIZE,
        height: SIZE,
    });
    assert!(
        app.world
            .resource_mut::<AcaciaRenderPipeline>()
            .remove_feature("acacia::temporal_anti_aliasing")
    );
    app.world.register_component::<WorldTransform3D>("WorldTransform3D");
    let target = FrameTargetDescriptor::game_view(SIZE, SIZE)
        .with_debug_readback()
        .with_usage(TextureUsages::COPY_DST)
        .create(gpu, app.world.resource_mut::<TextureStore>());
    app.add_resource(target.clone());
    let camera = app.world.spawn();
    app.world.add_component(
        camera,
        Camera3D {
            clear_mode: CameraClearMode::SolidColor,
            clear_color: [1.0, 0.0, 0.0, 1.0],
            ..Default::default()
        },
    );
    app.world.add_component(camera, WorldTransform3D::default());
    (app, target, camera)
}

pub(super) fn render(app: &mut App, target: &FrameTarget, gpu: &GpuDevice) -> Vec<u8> {
    app.run_frame(FrameExecution::UpdateAndRender);
    let textures = app.world.resource::<TextureStore>();
    let pixels = pollster::block_on(acacia_gpu::read_texture_rgba8(
        gpu,
        textures.texture(target.texture).unwrap(),
        SIZE,
        SIZE,
    ));
    drop(textures);
    pixels
}

pub(super) fn pixel(pixels: &[u8], x: u32) -> [u8; 4] {
    let start = ((32 * SIZE + x) * 4) as usize;
    pixels[start..start + 4].try_into().unwrap()
}
