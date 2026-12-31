//! What reading an `Animator3D` property costs.

use acacia_animation_core::ParameterLayout;
use acacia_benchmark_support::allocations_during;
use acacia_core::{AssetId, Entity};
use acacia_ecs::World;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::script_commands::{
    begin_script_overlay, clear_commands, end_script_overlay, enter_deferred, exit_deferred,
};

use super::*;

/// Every read of an animator property that is not a graph parameter.
fn read_properties(entity: Entity) -> [StatusCode; 6] {
    let entity = FfiEntity::from(entity);
    let (mut byte, mut real, mut len, mut clock) = (0_u8, 0.0_f32, 0_u32, [0_u8; 64]);
    [
        acacia_animator3d_get_speed(entity, Out::from(&mut real)),
        acacia_animator3d_get_update_mode(entity, Out::from(&mut byte)),
        // SAFETY: The buffer and its capacity are those of a live array.
        unsafe { acacia_animator3d_get_clock(entity, clock.as_mut_ptr(), clock.len() as i32, Out::from(&mut len)) },
        acacia_animator3d_get_root_motion_mode(entity, Out::from(&mut byte)),
        acacia_animator3d_get_lod_mode(entity, Out::from(&mut byte)),
        acacia_animator3d_get_lod_level(entity, Out::from(&mut byte)),
    ]
}

#[test]
fn reading_a_property_copies_no_animator() {
    crate::register();
    let mut layout = ParameterLayout::default();
    acacia_animation_core::engine::parameter_layout_float_names_mut(&mut layout).insert("speed".into(), 0);
    let mut world = World::new();
    let entity = world.spawn();
    world.insert(entity, engine::animator_new(AssetId::NIL, 0, &layout));
    let read_without_allocating = |state: &str| {
        let (statuses, allocations) = allocations_during(|| read_properties(entity));
        assert_eq!(statuses, [StatusCode::Ok; 6], "{state}");
        assert_eq!(allocations, 0, "{state}");
    };
    enter_world(&mut world, |_| {
        read_without_allocating("immediate");
        begin_script_overlay();
        enter_deferred();
        read_without_allocating("deferred");
        assert_eq!(acacia_animator3d_set_speed(entity.into(), 0.5), StatusCode::Ok);
        read_without_allocating("after a deferred write");
        exit_deferred();
        end_script_overlay();
    })
    .expect("no world is bound");
    clear_commands();
}
