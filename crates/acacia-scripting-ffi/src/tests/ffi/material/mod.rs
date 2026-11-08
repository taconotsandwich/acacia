use acacia_ecs::world::World;

use super::*;
use acacia_scripting_core::ffi::world_ptr::enter_world;

fn setup_world() -> World {
    let mut world = World::new();
    world.insert_resource(MaterialStore::new());
    world
}

mod pbr_slots;
mod project;

#[test]
fn create_and_get_color() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let uuid = uuid::Uuid::new_v4();
        let lo = uuid.as_u128() as u64;
        let hi = (uuid.as_u128() >> 64) as u64;

        let status = unsafe { acacia_material_create_unlit(lo, hi, 1.0, 0.0, 0.0, 1.0) };
        assert_eq!(status, StatusCode::Ok);

        let mut r = 0.0f32;
        let mut g = 0.0f32;
        let mut b = 0.0f32;
        let mut a = 0.0f32;
        let status = unsafe { acacia_material_get_color(lo, hi, &mut r, &mut g, &mut b, &mut a) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(r, 1.0);
        assert_eq!(g, 0.0);
        assert_eq!(b, 0.0);
        assert_eq!(a, 1.0);
    })
    .expect("no world is bound");
}

#[test]
fn set_color() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let uuid = uuid::Uuid::new_v4();
        let lo = uuid.as_u128() as u64;
        let hi = (uuid.as_u128() >> 64) as u64;

        unsafe { acacia_material_create_unlit(lo, hi, 1.0, 1.0, 1.0, 1.0) };
        let status = unsafe { acacia_material_set_color(lo, hi, 0.0, 1.0, 0.0, 0.5) };
        assert_eq!(status, StatusCode::Ok);

        let mut r = 0.0f32;
        let mut g = 0.0f32;
        let mut b = 0.0f32;
        let mut a = 0.0f32;
        unsafe { acacia_material_get_color(lo, hi, &mut r, &mut g, &mut b, &mut a) };
        assert_eq!(g, 1.0);
        assert_eq!(a, 0.5);
    })
    .expect("no world is bound");
}

#[test]
fn base_texture_round_trip_and_clear() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let uuid = uuid::Uuid::new_v4();
        let lo = uuid.as_u128() as u64;
        let hi = (uuid.as_u128() >> 64) as u64;
        let texture_id = uuid::Uuid::new_v4();

        unsafe { acacia_material_create_unlit(lo, hi, 1.0, 1.0, 1.0, 1.0) };
        let status =
            unsafe { acacia_material_set_base_texture(lo, hi, texture_id.as_bytes().as_ptr()) };
        assert_eq!(status, StatusCode::Ok);

        let mut out = [0u8; 16];
        let status = unsafe { acacia_material_get_base_texture(lo, hi, out.as_mut_ptr()) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(out, *texture_id.as_bytes());

        let empty = [0u8; 16];
        let status = unsafe { acacia_material_set_base_texture(lo, hi, empty.as_ptr()) };
        assert_eq!(status, StatusCode::Ok);
        let status = unsafe { acacia_material_get_base_texture(lo, hi, out.as_mut_ptr()) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(out, empty);
    })
    .expect("no world is bound");
}

#[test]
fn stylized_effect_mask_slots_round_trip() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let uuid = uuid::Uuid::new_v4();
        let lo = uuid.as_u128() as u64;
        let hi = (uuid.as_u128() >> 64) as u64;
        assert_eq!(
            unsafe { acacia_material_create_stylized(lo, hi, 1.0, 1.0, 1.0, 1.0) },
            StatusCode::Ok
        );

        for slot in [5, 6] {
            let texture = uuid::Uuid::new_v4();
            assert_eq!(
                unsafe {
                    acacia_material_set_stylized_texture(lo, hi, slot, texture.as_bytes().as_ptr())
                },
                StatusCode::Ok
            );
            let mut out = [0u8; 16];
            assert_eq!(
                unsafe { acacia_material_get_stylized_texture(lo, hi, slot, out.as_mut_ptr()) },
                StatusCode::Ok
            );
            assert_eq!(out, *texture.as_bytes());
        }
    })
    .expect("no world is bound");
}

#[test]
fn alpha_mode_round_trip() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let uuid = uuid::Uuid::new_v4();
        let lo = uuid.as_u128() as u64;
        let hi = (uuid.as_u128() >> 64) as u64;

        unsafe { acacia_material_create_unlit(lo, hi, 1.0, 1.0, 1.0, 1.0) };

        let status = unsafe { acacia_material_set_alpha_mode(lo, hi, 1, 0.5) };
        assert_eq!(status, StatusCode::Ok);

        let mut mode = 0u8;
        let mut cutoff = 0.0f32;
        let status = unsafe { acacia_material_get_alpha_mode(lo, hi, &mut mode, &mut cutoff) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(mode, 1);
        assert_eq!(cutoff, 0.5);
    })
    .expect("no world is bound");
}

#[test]
fn pbr_material_uses_common_color_and_alpha_api() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let uuid = uuid::Uuid::new_v4();
        let lo = uuid.as_u128() as u64;
        let hi = (uuid.as_u128() >> 64) as u64;

        let status = unsafe { acacia_material_create_pbr(lo, hi, 1.0, 1.0, 1.0, 1.0, 0.0, 0.5) };
        assert_eq!(status, StatusCode::Ok);

        let status = unsafe { acacia_material_set_color(lo, hi, 0.2, 0.4, 0.6, 0.8) };
        assert_eq!(status, StatusCode::Ok);

        let mut r = 0.0f32;
        let mut g = 0.0f32;
        let mut b = 0.0f32;
        let mut a = 0.0f32;
        let status = unsafe { acacia_material_get_color(lo, hi, &mut r, &mut g, &mut b, &mut a) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!((r, g, b, a), (0.2, 0.4, 0.6, 0.8));

        let status = unsafe { acacia_material_set_alpha_mode(lo, hi, 1, 0.35) };
        assert_eq!(status, StatusCode::Ok);

        let mut mode = 0u8;
        let mut cutoff = 0.0f32;
        let status = unsafe { acacia_material_get_alpha_mode(lo, hi, &mut mode, &mut cutoff) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(mode, 1);
        assert_eq!(cutoff, 0.35);
    })
    .expect("no world is bound");
}

#[test]
fn lit_material_uses_common_api_and_shininess() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let uuid = uuid::Uuid::new_v4();
        let lo = uuid.as_u128() as u64;
        let hi = (uuid.as_u128() >> 64) as u64;

        let status = unsafe { acacia_material_create_lit(lo, hi, 1.0, 0.5, 0.25, 1.0, 16.0) };
        assert_eq!(status, StatusCode::Ok);

        let mut kind = 255u8;
        let status = unsafe { acacia_material_get_pipeline_kind(lo, hi, &mut kind) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(kind, 1);

        let status = unsafe { acacia_material_set_color(lo, hi, 0.2, 0.4, 0.6, 0.8) };
        assert_eq!(status, StatusCode::Ok);

        let mut r = 0.0f32;
        let mut g = 0.0f32;
        let mut b = 0.0f32;
        let mut a = 0.0f32;
        let status = unsafe { acacia_material_get_color(lo, hi, &mut r, &mut g, &mut b, &mut a) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!((r, g, b, a), (0.2, 0.4, 0.6, 0.8));

        let status = unsafe { acacia_material_set_tiling(lo, hi, 2.0, 3.0) };
        assert_eq!(status, StatusCode::Ok);
        let status = unsafe { acacia_material_set_offset(lo, hi, 0.25, 0.5) };
        assert_eq!(status, StatusCode::Ok);

        let mut x = 0.0f32;
        let mut y = 0.0f32;
        let status = unsafe { acacia_material_get_tiling(lo, hi, &mut x, &mut y) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!((x, y), (2.0, 3.0));
        let status = unsafe { acacia_material_get_offset(lo, hi, &mut x, &mut y) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!((x, y), (0.25, 0.5));

        let mut shininess = 0.0f32;
        let status = unsafe { acacia_material_get_shininess(lo, hi, &mut shininess) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(shininess, 16.0);
        let status = unsafe { acacia_material_set_shininess(lo, hi, 48.0) };
        assert_eq!(status, StatusCode::Ok);
        let status = unsafe { acacia_material_get_shininess(lo, hi, &mut shininess) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(shininess, 48.0);
    })
    .expect("no world is bound");
}

#[test]
fn material_pipeline_kind_reports_native_kind() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let unlit_uuid = uuid::Uuid::new_v4();
        let unlit_lo = unlit_uuid.as_u128() as u64;
        let unlit_hi = (unlit_uuid.as_u128() >> 64) as u64;
        unsafe { acacia_material_create_unlit(unlit_lo, unlit_hi, 1.0, 1.0, 1.0, 1.0) };

        let pbr_uuid = uuid::Uuid::new_v4();
        let pbr_lo = pbr_uuid.as_u128() as u64;
        let pbr_hi = (pbr_uuid.as_u128() >> 64) as u64;
        unsafe { acacia_material_create_pbr(pbr_lo, pbr_hi, 1.0, 1.0, 1.0, 1.0, 0.0, 0.5) };

        let mut unlit_kind = 255u8;
        let status =
            unsafe { acacia_material_get_pipeline_kind(unlit_lo, unlit_hi, &mut unlit_kind) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(unlit_kind, 0);

        let mut pbr_kind = 255u8;
        let status = unsafe { acacia_material_get_pipeline_kind(pbr_lo, pbr_hi, &mut pbr_kind) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(pbr_kind, 2);
    })
    .expect("no world is bound");
}

#[test]
fn exists_and_destroy() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let uuid = uuid::Uuid::new_v4();
        let lo = uuid.as_u128() as u64;
        let hi = (uuid.as_u128() >> 64) as u64;

        assert_eq!(acacia_material_exists(lo, hi), 0);
        unsafe { acacia_material_create_unlit(lo, hi, 1.0, 1.0, 1.0, 1.0) };
        assert_eq!(acacia_material_exists(lo, hi), 1);

        let status = unsafe { acacia_material_destroy(lo, hi) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(acacia_material_exists(lo, hi), 0);
    })
    .expect("no world is bound");
}

#[test]
fn create_duplicate_fails() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let uuid = uuid::Uuid::new_v4();
        let lo = uuid.as_u128() as u64;
        let hi = (uuid.as_u128() >> 64) as u64;

        let status = unsafe { acacia_material_create_unlit(lo, hi, 1.0, 1.0, 1.0, 1.0) };
        assert_eq!(status, StatusCode::Ok);

        let status = unsafe { acacia_material_create_unlit(lo, hi, 0.0, 0.0, 0.0, 1.0) };
        assert_eq!(status, StatusCode::AlreadyExists);
    })
    .expect("no world is bound");
}

#[test]
fn get_color_null_ptr() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let status = unsafe {
            acacia_material_get_color(
                0,
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        assert_eq!(status, StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
}

#[test]
fn get_color_no_world() {
    let mut r = 0.0f32;
    let mut g = 0.0f32;
    let mut b = 0.0f32;
    let mut a = 0.0f32;
    let status = unsafe { acacia_material_get_color(0, 0, &mut r, &mut g, &mut b, &mut a) };
    assert_eq!(status, StatusCode::InternalError);
}

#[test]
fn invalid_alpha_mode() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let uuid = uuid::Uuid::new_v4();
        let lo = uuid.as_u128() as u64;
        let hi = (uuid.as_u128() >> 64) as u64;

        unsafe { acacia_material_create_unlit(lo, hi, 1.0, 1.0, 1.0, 1.0) };
        let status = unsafe { acacia_material_set_alpha_mode(lo, hi, 99, 0.0) };
        assert_eq!(status, StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
}

#[test]
fn tiling_round_trip() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let uuid = uuid::Uuid::new_v4();
        let lo = uuid.as_u128() as u64;
        let hi = (uuid.as_u128() >> 64) as u64;

        unsafe { acacia_material_create_unlit(lo, hi, 1.0, 1.0, 1.0, 1.0) };

        let status = unsafe { acacia_material_set_tiling(lo, hi, 2.0, 3.0) };
        assert_eq!(status, StatusCode::Ok);

        let mut x = 0.0f32;
        let mut y = 0.0f32;
        let status = unsafe { acacia_material_get_tiling(lo, hi, &mut x, &mut y) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(x, 2.0);
        assert_eq!(y, 3.0);
    })
    .expect("no world is bound");
}

#[test]
fn offset_round_trip() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let uuid = uuid::Uuid::new_v4();
        let lo = uuid.as_u128() as u64;
        let hi = (uuid.as_u128() >> 64) as u64;

        unsafe { acacia_material_create_unlit(lo, hi, 1.0, 1.0, 1.0, 1.0) };

        let status = unsafe { acacia_material_set_offset(lo, hi, 0.25, 0.5) };
        assert_eq!(status, StatusCode::Ok);

        let mut x = 0.0f32;
        let mut y = 0.0f32;
        let status = unsafe { acacia_material_get_offset(lo, hi, &mut x, &mut y) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(x, 0.25);
        assert_eq!(y, 0.5);
    })
    .expect("no world is bound");
}

#[test]
fn tiling_defaults_to_one_one() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let uuid = uuid::Uuid::new_v4();
        let lo = uuid.as_u128() as u64;
        let hi = (uuid.as_u128() >> 64) as u64;

        unsafe { acacia_material_create_unlit(lo, hi, 1.0, 1.0, 1.0, 1.0) };

        let mut x = 0.0f32;
        let mut y = 0.0f32;
        let status = unsafe { acacia_material_get_tiling(lo, hi, &mut x, &mut y) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(x, 1.0);
        assert_eq!(y, 1.0);
    })
    .expect("no world is bound");
}

#[test]
fn offset_defaults_to_zero_zero() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let uuid = uuid::Uuid::new_v4();
        let lo = uuid.as_u128() as u64;
        let hi = (uuid.as_u128() >> 64) as u64;

        unsafe { acacia_material_create_unlit(lo, hi, 1.0, 1.0, 1.0, 1.0) };

        let mut x = 1.0f32;
        let mut y = 1.0f32;
        let status = unsafe { acacia_material_get_offset(lo, hi, &mut x, &mut y) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(x, 0.0);
        assert_eq!(y, 0.0);
    })
    .expect("no world is bound");
}
