use std::mem::MaybeUninit;

use acacia_ecs::world::World;

use super::*;
use acacia_scripting_core::ffi::world_ptr::enter_world;

fn setup_world() -> World {
    let mut world = World::new();
    world.insert_resource(MaterialStore::new());
    world
}

/// Calls a getter with one out slot and returns the value it wrote.
fn read_out<T>(get: impl FnOnce(Out<'_, T>) -> StatusCode) -> T {
    let mut slot = MaybeUninit::uninit();
    assert_eq!(get(Some(&mut slot)), StatusCode::Ok);
    // SAFETY: the export returned Ok, so it wrote the slot.
    unsafe { slot.assume_init() }
}

/// Calls a getter with two out slots and returns the values it wrote.
fn read_out2<A, B>(get: impl FnOnce(Out<'_, A>, Out<'_, B>) -> StatusCode) -> (A, B) {
    let mut a = MaybeUninit::uninit();
    let mut b = MaybeUninit::uninit();
    assert_eq!(get(Some(&mut a), Some(&mut b)), StatusCode::Ok);
    // SAFETY: the export returned Ok, so it wrote both slots.
    unsafe { (a.assume_init(), b.assume_init()) }
}

fn color(lo: u64, hi: u64) -> [f32; 4] {
    let mut out = [MaybeUninit::uninit(); 4];
    let [r, g, b, a] = &mut out;
    let status = acacia_material_get_color(lo, hi, Some(r), Some(g), Some(b), Some(a));
    assert_eq!(status, StatusCode::Ok);
    // SAFETY: the export returned Ok, so it wrote every slot.
    unsafe { out.map(|slot| slot.assume_init()) }
}

mod args;
mod pbr_slots;
mod project;

#[test]
fn create_and_get_color() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let uuid = uuid::Uuid::new_v4();
        let lo = uuid.as_u128() as u64;
        let hi = (uuid.as_u128() >> 64) as u64;

        let status = acacia_material_create_unlit(lo, hi, 1.0, 0.0, 0.0, 1.0);
        assert_eq!(status, StatusCode::Ok);

        assert_eq!(color(lo, hi), [1.0, 0.0, 0.0, 1.0]);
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

        acacia_material_create_unlit(lo, hi, 1.0, 1.0, 1.0, 1.0);
        let status = acacia_material_set_color(lo, hi, 0.0, 1.0, 0.0, 0.5);
        assert_eq!(status, StatusCode::Ok);

        let [_, g, _, a] = color(lo, hi);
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

        acacia_material_create_unlit(lo, hi, 1.0, 1.0, 1.0, 1.0);
        let status = acacia_material_set_base_texture(lo, hi, Some(texture_id.as_bytes()));
        assert_eq!(status, StatusCode::Ok);
        let out = read_out(|out| acacia_material_get_base_texture(lo, hi, out));
        assert_eq!(out, *texture_id.as_bytes());

        let empty = [0u8; 16];
        let status = acacia_material_set_base_texture(lo, hi, Some(&empty));
        assert_eq!(status, StatusCode::Ok);
        let out = read_out(|out| acacia_material_get_base_texture(lo, hi, out));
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
            acacia_material_create_stylized(lo, hi, 1.0, 1.0, 1.0, 1.0),
            StatusCode::Ok
        );

        for slot in [5, 6] {
            let texture = uuid::Uuid::new_v4();
            assert_eq!(
                acacia_material_set_stylized_texture(lo, hi, slot, Some(texture.as_bytes())),
                StatusCode::Ok
            );
            let out = read_out(|out| acacia_material_get_stylized_texture(lo, hi, slot, out));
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

        acacia_material_create_unlit(lo, hi, 1.0, 1.0, 1.0, 1.0);

        let status = acacia_material_set_alpha_mode(lo, hi, 1, 0.5);
        assert_eq!(status, StatusCode::Ok);

        let alpha = read_out2(|mode, cutoff| acacia_material_get_alpha_mode(lo, hi, mode, cutoff));
        assert_eq!(alpha, (1, 0.5));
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

        let status = acacia_material_create_pbr(lo, hi, 1.0, 1.0, 1.0, 1.0, 0.0, 0.5);
        assert_eq!(status, StatusCode::Ok);

        let status = acacia_material_set_color(lo, hi, 0.2, 0.4, 0.6, 0.8);
        assert_eq!(status, StatusCode::Ok);

        assert_eq!(color(lo, hi), [0.2, 0.4, 0.6, 0.8]);

        let status = acacia_material_set_alpha_mode(lo, hi, 1, 0.35);
        assert_eq!(status, StatusCode::Ok);

        let alpha = read_out2(|mode, cutoff| acacia_material_get_alpha_mode(lo, hi, mode, cutoff));
        assert_eq!(alpha, (1, 0.35));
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

        let status = acacia_material_create_lit(lo, hi, 1.0, 0.5, 0.25, 1.0, 16.0);
        assert_eq!(status, StatusCode::Ok);

        let kind = read_out(|out| acacia_material_get_pipeline_kind(lo, hi, out));
        assert_eq!(kind, 1);

        let status = acacia_material_set_color(lo, hi, 0.2, 0.4, 0.6, 0.8);
        assert_eq!(status, StatusCode::Ok);

        assert_eq!(color(lo, hi), [0.2, 0.4, 0.6, 0.8]);

        let status = acacia_material_set_tiling(lo, hi, 2.0, 3.0);
        assert_eq!(status, StatusCode::Ok);
        let status = acacia_material_set_offset(lo, hi, 0.25, 0.5);
        assert_eq!(status, StatusCode::Ok);

        let tiling = read_out2(|x, y| acacia_material_get_tiling(lo, hi, x, y));
        assert_eq!(tiling, (2.0, 3.0));
        let offset = read_out2(|x, y| acacia_material_get_offset(lo, hi, x, y));
        assert_eq!(offset, (0.25, 0.5));

        let shininess = read_out(|out| acacia_material_get_shininess(lo, hi, out));
        assert_eq!(shininess, 16.0);
        let status = acacia_material_set_shininess(lo, hi, 48.0);
        assert_eq!(status, StatusCode::Ok);
        let shininess = read_out(|out| acacia_material_get_shininess(lo, hi, out));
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
        acacia_material_create_unlit(unlit_lo, unlit_hi, 1.0, 1.0, 1.0, 1.0);

        let pbr_uuid = uuid::Uuid::new_v4();
        let pbr_lo = pbr_uuid.as_u128() as u64;
        let pbr_hi = (pbr_uuid.as_u128() >> 64) as u64;
        acacia_material_create_pbr(pbr_lo, pbr_hi, 1.0, 1.0, 1.0, 1.0, 0.0, 0.5);

        let unlit_kind = read_out(|out| acacia_material_get_pipeline_kind(unlit_lo, unlit_hi, out));
        assert_eq!(unlit_kind, 0);

        let pbr_kind = read_out(|out| acacia_material_get_pipeline_kind(pbr_lo, pbr_hi, out));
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
        acacia_material_create_unlit(lo, hi, 1.0, 1.0, 1.0, 1.0);
        assert_eq!(acacia_material_exists(lo, hi), 1);

        let status = acacia_material_destroy(lo, hi);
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

        let status = acacia_material_create_unlit(lo, hi, 1.0, 1.0, 1.0, 1.0);
        assert_eq!(status, StatusCode::Ok);

        let status = acacia_material_create_unlit(lo, hi, 0.0, 0.0, 0.0, 1.0);
        assert_eq!(status, StatusCode::AlreadyExists);
    })
    .expect("no world is bound");
}

#[test]
fn get_color_no_world() {
    let mut out = [MaybeUninit::uninit(); 4];
    let [r, g, b, a] = &mut out;
    let status = acacia_material_get_color(0, 0, Some(r), Some(g), Some(b), Some(a));
    assert_eq!(status, StatusCode::InternalError);
}

#[test]
fn invalid_alpha_mode() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let uuid = uuid::Uuid::new_v4();
        let lo = uuid.as_u128() as u64;
        let hi = (uuid.as_u128() >> 64) as u64;

        acacia_material_create_unlit(lo, hi, 1.0, 1.0, 1.0, 1.0);
        let status = acacia_material_set_alpha_mode(lo, hi, 99, 0.0);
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

        acacia_material_create_unlit(lo, hi, 1.0, 1.0, 1.0, 1.0);

        let status = acacia_material_set_tiling(lo, hi, 2.0, 3.0);
        assert_eq!(status, StatusCode::Ok);

        let tiling = read_out2(|x, y| acacia_material_get_tiling(lo, hi, x, y));
        assert_eq!(tiling, (2.0, 3.0));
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

        acacia_material_create_unlit(lo, hi, 1.0, 1.0, 1.0, 1.0);

        let status = acacia_material_set_offset(lo, hi, 0.25, 0.5);
        assert_eq!(status, StatusCode::Ok);

        let offset = read_out2(|x, y| acacia_material_get_offset(lo, hi, x, y));
        assert_eq!(offset, (0.25, 0.5));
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

        acacia_material_create_unlit(lo, hi, 1.0, 1.0, 1.0, 1.0);

        let tiling = read_out2(|x, y| acacia_material_get_tiling(lo, hi, x, y));
        assert_eq!(tiling, (1.0, 1.0));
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

        acacia_material_create_unlit(lo, hi, 1.0, 1.0, 1.0, 1.0);

        let mut x = MaybeUninit::new(1.0);
        let mut y = MaybeUninit::new(1.0);
        let status = acacia_material_get_offset(lo, hi, Some(&mut x), Some(&mut y));
        assert_eq!(status, StatusCode::Ok);
        // SAFETY: the slots start initialized and the export only stores whole values.
        assert_eq!(unsafe { (x.assume_init(), y.assume_init()) }, (0.0, 0.0));
    })
    .expect("no world is bound");
}
