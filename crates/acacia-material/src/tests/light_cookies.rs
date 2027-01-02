use super::*;
use acacia_core::engine::EntityBits;

#[test]
fn cookie_uniform_layout_matches_wgsl_limits() {
    assert_eq!(std::mem::size_of::<GpuLightCookie>(), 64);
    assert_eq!(std::mem::size_of::<LightCookieTable>(), MAX_LIGHT_COOKIE_SLOTS * 64);
    assert!(
        std::mem::size_of::<LightCookieTable>() <= 16_384,
        "LightCookieTable must fit inside the 16 KiB minimum WebGPU uniform buffer limit"
    );
}

#[test]
fn empty_light_cookies_resource_reports_no_slots_or_buffers() {
    let cookies = LightCookies3D::new();
    assert!(!cookies.is_active());
    assert!(cookies.atlas_view().is_none());
    assert!(cookies.table_buffer().is_none());
    assert_eq!(cookies.cookie_slot(Entity::new(0, 0)), LIGHT_PARAM_NONE);
    assert_eq!(cookies.ies_slot(Entity::new(0, 0)), LIGHT_PARAM_NONE);
    assert_eq!(cookies.atlas_stats().copy_count, 0);
}

#[test]
fn cookie_projection_rows_match_unmirrored_projector_convention() {
    use std::f32::consts::{FRAC_PI_4, PI};

    // Light rotated 180 deg around Y shines along world -Z with world +Y up.
    // From the light looking along its beam, world +X is screen-right (+u) and
    // world +Y is screen-top (-v).
    let rot = Quat::from_rotation_y(PI);
    let planar = planar_cookie_record(Vec3::ZERO, rot, Vec2::new(4.0, 4.0), [0.0, 0.0, 1.0, 1.0]);
    let sample_planar = |p: Vec3| -> (f32, f32) {
        let u = planar.row0[0] * p.x + planar.row0[1] * p.y + planar.row0[2] * p.z + planar.row0[3];
        let v = planar.row1[0] * p.x + planar.row1[1] * p.y + planar.row1[2] * p.z + planar.row1[3];
        (u, v)
    };
    let (u_tr, v_tr) = sample_planar(Vec3::new(1.0, 1.0, 0.0));
    let (u_bl, v_bl) = sample_planar(Vec3::new(-1.0, -1.0, 0.0));
    assert!((u_tr - 0.75).abs() < 1e-5 && (v_tr - 0.25).abs() < 1e-5);
    assert!((u_bl - 0.25).abs() < 1e-5 && (v_bl - 0.75).abs() < 1e-5);

    let spot = spot_cookie_record(Vec3::new(0.0, 0.0, 2.0), rot, FRAC_PI_4, [0.0, 0.0, 1.0, 1.0]);
    let sample_spot = |p: Vec3| -> (f32, f32) {
        let z = spot.row2[0] * p.x + spot.row2[1] * p.y + spot.row2[2] * p.z + spot.row2[3];
        let u = (spot.row0[0] * p.x + spot.row0[1] * p.y + spot.row0[2] * p.z + spot.row0[3]) / z + 0.5;
        let v = (spot.row1[0] * p.x + spot.row1[1] * p.y + spot.row1[2] * p.z + spot.row1[3]) / z + 0.5;
        (u, v)
    };
    let (su_tr, sv_tr) = sample_spot(Vec3::new(1.0, 1.0, 0.0));
    let (su_bl, sv_bl) = sample_spot(Vec3::new(-1.0, -1.0, 0.0));
    assert!((su_tr - 0.75).abs() < 1e-5 && (sv_tr - 0.25).abs() < 1e-5);
    assert!((su_bl - 0.25).abs() < 1e-5 && (sv_bl - 0.75).abs() < 1e-5);
}
