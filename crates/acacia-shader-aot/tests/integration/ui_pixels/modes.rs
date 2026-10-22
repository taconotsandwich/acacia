use acacia_ecs::{GlobalTransform2D, World};
use acacia_render::feature::RenderFeature;
use acacia_render::{CameraSourceKind, CurrentRenderCamera, CurrentRenderView, RenderViewSpace};
use acacia_ui_paint::batch::{
    UiCanvasDrawEntry, UiOverlayDrawList, UiScreenCameraDrawList, UiWorldSpaceDrawList,
};
use acacia_ui_paint::feature::{UiOverlayFeature, UiScreenCameraFeature, UiWorldSpaceFeature};

#[derive(Debug, Clone, Copy)]
pub enum CanvasMode {
    Overlay,
    Camera {
        screen_rect: Option<[i32; 4]>,
    },
    World {
        projection: glam::Mat4,
        depth_test: bool,
        depth_attachment: bool,
    },
}

pub fn prepare(
    world: &mut World,
    mut entry: UiCanvasDrawEntry,
    mode: CanvasMode,
) -> Box<dyn RenderFeature> {
    let camera = acacia_core::Entity::new(100, 1);
    match mode {
        CanvasMode::Overlay => {
            world.insert_resource(UiOverlayDrawList {
                entries: vec![entry],
            });
            Box::new(UiOverlayFeature)
        }
        CanvasMode::Camera { screen_rect } => {
            entry.target_camera = Some(camera);
            entry.screen_rect = screen_rect;
            entry.depth_test = true;
            world.insert_resource(CurrentRenderCamera {
                entity: Some(camera),
                is_main: true,
                target_texture: None,
                kind: Some(CameraSourceKind::Camera3D),
                culling_mask: u32::MAX,
            });
            world.insert_resource(UiScreenCameraDrawList {
                entries: vec![entry],
            });
            Box::new(UiScreenCameraFeature)
        }
        CanvasMode::World {
            projection,
            depth_test,
            depth_attachment,
        } => {
            world.register_component::<GlobalTransform2D>("GlobalTransform2D");
            let placement = world.spawn();
            world.add_component(placement, GlobalTransform2D::identity());
            entry.world_placement = Some(placement);
            entry.world_size = [2.0; 2];
            entry.pixels_per_unit = super::SIZE as f32 / 2.0;
            entry.depth_test = depth_test;
            world.insert_resource(CurrentRenderView {
                entity: Some(camera),
                space: RenderViewSpace::World2D,
                view_projection: projection,
                camera_rotation: glam::Quat::IDENTITY,
                target_texture: None,
            });
            world.insert_resource(UiWorldSpaceDrawList {
                entries: vec![entry],
            });
            Box::new(UiWorldSpaceFeature::new("ldr", depth_attachment))
        }
    }
}

pub fn scene_depth(
    gpu: &acacia_gpu::GpuDevice,
    textures: &mut acacia_gpu::TextureStore,
    [width, height]: [u32; 2],
) -> acacia_gpu::TextureHandle {
    use acacia_gpu::api::{
        CommandEncoderDescriptor, RenderPassDepthStencilAttachment, RenderPassDescriptor,
    };
    use acacia_gpu::{
        Extent3d, LoadOp, Operations, StoreOp, TextureDescriptor, TextureDimension, TextureUsages,
    };
    let depth = textures.create(
        gpu,
        &TextureDescriptor {
            label: "ui_pixel_scene_depth",
            size: Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            format: acacia_render::RenderTargetSettings::default().depth_format,
            usage: TextureUsages::RENDER_ATTACHMENT,
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
        },
    );
    let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
        label: Some("ui pixel scene depth"),
    });
    {
        let _pass = encoder.begin_render_pass(&RenderPassDescriptor {
            label: Some("ui pixel scene depth"),
            depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
                view: textures.view(depth).unwrap(),
                depth_ops: Some(Operations {
                    load: LoadOp::Clear(0.25),
                    store: StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
    }
    gpu.submit(encoder.finish())
        .expect("initialize scene depth");
    depth
}
