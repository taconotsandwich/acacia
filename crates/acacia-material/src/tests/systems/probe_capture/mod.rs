use super::*;
use acacia_core::engine::ToGlam;
#[test]
fn mirrored_face_camera_rays_match_the_shared_cube_convention() {
    let uv = Vec2::new(0.37, -0.21);
    for face in 0..6 {
        let mut world = World::new();
        let entity = world.spawn();
        let planned = plan_probe_face(&world, entity, Vec3::ZERO, u32::MAX, face);
        let inverse = planned.receiver().inverse_view_projection;
        let got = inverse.project_point3(Vec3::new(-uv.x, -uv.y, 0.5)).normalize();
        let expected = match face {
            0 => Vec3::new(1.0, -uv.y, -uv.x),
            1 => Vec3::new(-1.0, -uv.y, uv.x),
            2 => Vec3::new(uv.x, 1.0, uv.y),
            3 => Vec3::new(uv.x, -1.0, -uv.y),
            4 => Vec3::new(uv.x, -uv.y, 1.0),
            _ => Vec3::new(-uv.x, -uv.y, -1.0),
        }
        .normalize();
        assert!(
            (got - expected).length() < 0.00001,
            "face{face}: {got:?} vs {expected:?}"
        );
    }
}

#[test]
fn planned_probe_receiver_retains_actual_query_and_unjittered_camera() {
    let mut world = World::new();
    let entity = world.spawn();
    let position = Vec3::new(12.0, 7.0, -4.0);
    let planned = plan_probe_face(&world, entity, position, 3, 4);
    let receiver = planned.receiver();
    assert!(receiver.capture);
    assert_eq!(receiver.clip_margin, Vec2::ZERO);
    assert_eq!(receiver.camera_entity, Some(entity));
    let zones = receiver.zones.as_ref().expect("probe receiver retains zone query");
    assert!(matches!(
        &zones.query,
        acacia_zone::ZoneQuery::Query3D(query) if query.point().to_glam() == position
    ));
    assert_eq!(
        acacia_zone::engine::zone_query_layers(&zones.query),
        acacia_zone::ZoneLayerMask::ALL
    );
    assert_eq!(zones.anchor, None);
    assert_eq!(planned.job.camera.culling_mask(), acacia_app::RenderLayerMask::new(3));
    assert_eq!(receiver.inverse_view_projection, planned.view.view_projection.inverse());
    assert!(receiver.corners().iter().all(|corner| corner.is_finite()));
}
