use std::f32::consts::PI;

use acacia_app::{App, DefaultPlugins, FrameExecution};
use acacia_ecs::{Entity, WorldTransform3D};
use acacia_gpu::{GpuDevice, TextureStore};
use acacia_material::{LitPlugin, PbrPlugin, UnlitPlugin};
use acacia_render::{
    AcaciaRenderer, CameraClearMode, FrameTarget, FrameTargetDescriptor, RenderTargetSettings, ScreenSize,
};
use acacia_render3d::{Camera3D, CameraLens, ProjectionType, RenderPlugin3D};
use acacia_rhi::TextureUsages;
use acacia_shader::ShaderVariantCache;
use acacia_shader_groups::{CrateRegistry, ShaderRegistry};
use acacia_shader_test_support::{SIZE, shader_backend};
use glam::{Quat, Vec3};

#[cfg(feature = "acacia-lighting2d")]
use acacia_loader::Handle;
#[cfg(feature = "acacia-lighting2d")]
use acacia_render2d::{InterleavedCamera2DPlugin, PixelsPerUnit, RenderPlugin2D, SpritePlugin, TextureAtlas};

#[derive(Debug, Clone, Copy)]
pub(crate) enum Pixel {
    Reddish,
    Greenish,
    Bluish,
}

impl Pixel {
    pub(crate) fn matches(self, got: [u8; 4]) -> bool {
        let mostly = |main: usize| {
            got[3] == 255
                && got[main] >= 96
                && (0..3)
                    .filter(|&other| other != main)
                    .all(|other| u16::from(got[main]) >= u16::from(got[other]) + 64)
        };
        match self {
            Self::Reddish => mostly(0),
            Self::Greenish => mostly(1),
            Self::Bluish => mostly(2),
        }
    }
}

pub(crate) fn composed_mixed_app(
    gpu: &GpuDevice,
    lit: bool,
    registries: &[CrateRegistry],
    camera2d_jobs: bool,
    sample_count: u32,
) -> (App, FrameTarget, Entity) {
    let mut registry = ShaderRegistry::default();
    acacia_rendering_shader_aot::register(&mut registry);
    acacia_post_shader_aot::register(&mut registry);
    acacia_rendering3d_shader_aot::register(&mut registry);
    #[cfg(feature = "acacia-lighting2d")]
    {
        acacia_rendering2d_shader_aot::register(&mut registry);
        if lit {
            acacia_light2d_shader_aot::register(&mut registry);
        }
    }
    #[cfg(not(feature = "acacia-lighting2d"))]
    {
        assert!(!lit, "lit mixed-camera scenes require acacia-lighting2d");
        let _ = camera2d_jobs;
    }
    registry.registries.extend_from_slice(registries);
    let shaders = acacia_shader_test_support::shared_library(&registry, shader_backend(gpu));
    let mut app = App::new();
    app.add_plugins(DefaultPlugins);
    app.add_resource(ShaderVariantCache::new(shaders));
    acacia_gpu::GpuPlugin::insert_device(&mut app, gpu.clone());
    app.add_plugin(RenderPlugin3D);
    app.add_resource(RenderTargetSettings {
        sample_count,
        ..Default::default()
    });
    acacia_post::install_fullscreen_pipelines(&mut app.world);
    app.add_plugin(UnlitPlugin);
    app.add_plugin(LitPlugin);
    app.add_plugin(PbrPlugin);
    app.add_plugin(acacia_line::LinePlugin);
    app.add_resource(ScreenSize::new(SIZE, SIZE));
    #[cfg(feature = "acacia-lighting2d")]
    {
        app.add_resource(PixelsPerUnit::new(1.0));
        app.add_plugin(SpritePlugin);
        if lit {
            app.add_plugin(acacia_light2d::LightPlugin2D);
        }
        app.add_plugin(RenderPlugin2D);
        if camera2d_jobs {
            app.add_plugin(InterleavedCamera2DPlugin);
        }
    }
    assert!(
        app.world
            .resource_mut::<AcaciaRenderer>()
            .remove_feature("acacia::temporal_anti_aliasing")
    );
    acacia_render::config::assemble_default_renderers(&mut app.world).unwrap();
    app.world.register_component::<WorldTransform3D>("WorldTransform3D");
    let target = FrameTargetDescriptor::game_view(SIZE, SIZE)
        .with_debug_readback()
        .with_usage(TextureUsages::COPY_DST)
        .create(gpu, &mut app.world.resource_mut::<TextureStore>());
    app.add_resource(target.clone());
    let camera = app.world.spawn();
    app.world.add_component(
        camera,
        Camera3D::default()
            .with_clear_mode(CameraClearMode::SolidColor)
            .with_clear_color([1.0, 0.0, 0.0, 1.0]),
    );
    app.world.add_component(camera, WorldTransform3D::default());
    (app, target, camera)
}

pub(crate) fn look_orthographically(app: &mut App, camera3d: Entity) {
    let half = 32.0;
    let mut view = app.world.get_component_mut::<Camera3D>(camera3d).unwrap();
    view.set_projection_type(ProjectionType::Orthographic {
        left: -half,
        right: half,
        bottom: -half,
        top: half,
    });
    let lens = view.lens();
    view.set_lens(CameraLens {
        near_clip: 0.1,
        far_clip: 1000.0,
        ..lens
    });
    *app.world.get_component_mut::<WorldTransform3D>(camera3d).unwrap() =
        acacia_ecs::engine::world_transform_3d(Vec3::new(0.0, 0.0, 111.0), Quat::from_rotation_y(PI), Vec3::ONE);
}

pub(crate) fn render(app: &mut App, target: &FrameTarget, gpu: &GpuDevice) -> Vec<u8> {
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

pub(crate) fn pixel(pixels: &[u8], x: u32) -> [u8; 4] {
    let start = ((32 * SIZE + x) * 4) as usize;
    pixels[start..start + 4].try_into().unwrap()
}

#[cfg(feature = "acacia-lighting2d")]
pub(crate) fn atlas(app: &mut App, gpu: &GpuDevice, texel: [u8; 4]) -> Handle<TextureAtlas> {
    let mut textures = app.world.resource_mut::<TextureStore>();
    let atlas_texture =
        acacia_shader_test_support::texture(gpu, &mut textures, acacia_rhi::TextureFormat::Rgba8UnormSrgb);
    gpu.write_texture(
        acacia_gpu::api::TexelCopyTextureInfo {
            texture: textures.texture(atlas_texture).unwrap(),
            mip_level: 0,
            origin: acacia_rhi::Origin3d::default(),
            aspect: acacia_rhi::TextureAspect::All,
        },
        &texel.repeat((SIZE * SIZE) as usize),
        acacia_rhi::BufferDataLayout {
            offset: 0,
            bytes_per_row: Some(SIZE * 4),
            rows_per_image: Some(SIZE),
        },
        acacia_rhi::Extent3d {
            width: SIZE,
            height: SIZE,
            depth_or_array_layers: 1,
        },
    )
    .unwrap();
    acacia_shader_test_support::loaded(acacia_render2d::engine::texture_atlas_from_data(
        acacia_render2d::engine::TextureAtlasData {
            gpu_texture: Some(atlas_texture),
            width: SIZE,
            height: SIZE,
            ..Default::default()
        },
    ))
}
