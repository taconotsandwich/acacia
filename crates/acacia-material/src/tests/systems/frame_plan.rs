use super::*;
use acacia_core::engine::ToGlam;
use acacia_ecs::World;
use acacia_gpu::GpuTextureId;
use acacia_render::{FrameTarget, FrameTargetKind, RenderTargetSettings};
use acacia_rhi::TextureFormat;

fn target_world() -> World {
    let mut world = World::new();
    world.insert_resource(FrameTarget::imported(
        FrameTargetKind::Test,
        GpuTextureId::PLACEHOLDER,
        1920,
        1080,
        TextureFormat::Rgba8UnormSrgb,
    ));
    world.insert_resource(RenderTargetSettings {
        render_scale: 0.5,
        ..Default::default()
    });
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    world
}

#[test]
fn exclusive_camera_receiver_matches_the_retained_output_and_actual_scaled_extent() {
    let mut world = target_world();
    for (priority, layers) in [(1, 3), (10, 7)] {
        let entity = world.spawn();
        world.add_component(
            entity,
            Camera3D::default()
                .with_priority(priority)
                .with_zone_layers(acacia_zone::ZoneLayerMask::new(layers))
                .with_viewport(CameraViewport {
                    width: 0.5,
                    ..CameraViewport::FULL
                })
                .expect("valid viewport"),
        );
        world.add_component(
            entity,
            acacia_ecs::engine::world_transform_3d(Vec3::new(7.0, 12.0, -4.0), glam::Quat::IDENTITY, glam::Vec3::ONE),
        );
        if priority == 1 {
            world.insert_resource(ExclusiveCamera3D(entity));
        }
    }
    acacia_zone::engine::prepare_zones(&mut world);
    let outputs: Vec<_> = camera_3d_cameras(&world)
        .into_iter()
        .map(|(_, output)| output)
        .collect();
    assert_eq!(outputs.len(), 1);
    let output = &outputs[0];
    prepare_receiver_views(&mut world, &outputs).unwrap();
    let receivers = world.resource::<FrameRenderViews>();
    assert_eq!(receivers.0.len(), 1);
    let receiver = receivers.0[0].clone();
    assert_eq!(receiver.camera_entity, output.camera_entity());
    let zones = receiver.zones.as_ref().expect("receiver retains zone query");
    assert!(matches!(
        &zones.query,
        acacia_zone::ZoneQuery::Query3D(query) if query.point().to_glam() == Vec3::new(7.0, 12.0, -4.0)
    ));
    assert_eq!(
        acacia_zone::engine::zone_query_layers(&zones.query),
        acacia_zone::ZoneLayerMask::new(3)
    );
    assert_eq!(zones.anchor, None);
    assert_eq!(
        output
            .zone_query()
            .map(acacia_zone::engine::zone_query_snapshot_revision),
        Some(acacia_zone::engine::zone_query_snapshot_revision(&zones.query))
    );
    assert_eq!(receiver.clip_margin, Vec2::new(1.0 / 480.0, 1.0 / 540.0));
    assert_eq!(
        receiver.inverse_view_projection,
        output.view().unwrap().unjittered_view_projection.inverse()
    );
    assert!(receiver.corners().iter().all(|point| point.is_finite()));
}

#[test]
fn retained_fallback_uses_the_uploaded_inverse_and_no_invented_zone_query() {
    let inverse = Mat4::from_translation(Vec3::new(11.0, 17.0, -23.0));
    let mut uniforms: CameraUniforms = bytemuck::Zeroable::zeroed();
    uniforms.inv_view_proj = inverse.to_cols_array_2d();
    uniforms.view_proj = inverse.inverse().to_cols_array_2d();
    uniforms.unjittered_view_proj = Mat4::IDENTITY.to_cols_array_2d();
    let output = RenderOutputDescriptor::default();
    let receiver = retained_receiver(&uniforms, &output);
    assert_eq!(receiver.inverse_view_projection, inverse);
    assert_eq!(receiver.clip_margin, Vec2::ZERO);
    assert!(receiver.zones.is_none());
    assert!(receiver.camera_entity.is_none());
    assert_eq!(
        receiver.corners()[0],
        inverse.project_point3(Vec3::new(-1.0, -1.0, 0.0))
    );
    assert_eq!(receiver.environment_effects, output.environment_effects());
}

#[test]
fn no_camera_or_retained_upload_publishes_no_fabricated_3d_receiver() {
    let mut world = target_world();
    assert!(camera_3d_cameras(&world).is_empty());
    prepare_receiver_views(&mut world, &[RenderOutputDescriptor::default()]).unwrap();
    assert!(world.resource::<FrameRenderViews>().0.is_empty());
}
