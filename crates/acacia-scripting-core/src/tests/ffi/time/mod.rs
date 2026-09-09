use acacia_ecs::world::World;

use crate::ffi::world_ptr::{clear_world_ptr, set_world_ptr};

use super::*;

#[test]
fn time_elapsed_default() {
    let mut world = World::new();
    world.insert_resource(TimeResource::default());
    set_world_ptr(&mut world as *mut World);
    assert_eq!(acacia_time_get_elapsed(), 0.0);
    clear_world_ptr();
}

#[test]
fn time_delta_time_default() {
    let mut world = World::new();
    world.insert_resource(TimeResource::default());
    set_world_ptr(&mut world as *mut World);
    assert_eq!(acacia_time_get_delta_time(), 0.0);
    clear_world_ptr();
}

#[test]
fn time_fixed_delta_time_default() {
    let mut world = World::new();
    world.insert_resource(TimeResource::default());
    set_world_ptr(&mut world as *mut World);
    let fdt = acacia_time_get_fixed_delta_time();
    assert!((fdt - 1.0 / 60.0).abs() < 1e-6);
    clear_world_ptr();
}

#[test]
fn time_frame_count_default() {
    let mut world = World::new();
    world.insert_resource(TimeResource::default());
    set_world_ptr(&mut world as *mut World);
    assert_eq!(acacia_time_get_frame_count(), 0);
    clear_world_ptr();
}

#[test]
fn time_fixed_tick_count_reads_the_live_scheduler_clock() {
    let mut world = World::new();
    set_world_ptr(&mut world as *mut World);
    assert_eq!(acacia_time_get_fixed_tick_count(), 0);
    world.insert_resource(acacia_ecs::FixedTimestep::default());
    world.resource_mut::<acacia_ecs::FixedTimestep>().tick_count = 12;
    assert_eq!(acacia_time_get_fixed_tick_count(), 12);
    clear_world_ptr();
}

#[test]
fn time_scale_default() {
    let mut world = World::new();
    world.insert_resource(TimeResource::default());
    set_world_ptr(&mut world as *mut World);
    assert_eq!(acacia_time_get_scale(), 1.0);
    clear_world_ptr();
}

#[test]
fn time_scale_set_and_get() {
    let mut world = World::new();
    world.insert_resource(TimeResource::default());
    set_world_ptr(&mut world as *mut World);
    let status = acacia_time_set_scale(0.5);
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(acacia_time_get_scale(), 0.5);
    clear_world_ptr();
}

#[test]
fn time_no_world_returns_defaults() {
    clear_world_ptr();
    assert_eq!(acacia_time_get_elapsed(), 0.0);
    assert_eq!(acacia_time_get_delta_time(), 0.0);
    let fdt = acacia_time_get_fixed_delta_time();
    assert!((fdt - 1.0 / 60.0).abs() < 1e-6);
    assert_eq!(acacia_time_get_frame_count(), 0);
    assert_eq!(acacia_time_get_scale(), 1.0);
    assert_eq!(acacia_time_get_fixed_tick_count(), 0);
}

#[test]
fn time_set_scale_no_world_returns_error() {
    clear_world_ptr();
    let status = acacia_time_set_scale(2.0);
    assert_eq!(status, StatusCode::InternalError);
}

#[test]
fn time_set_scale_rejects_invalid_values_before_world_access() {
    clear_world_ptr();
    assert_eq!(acacia_time_set_scale(f32::NAN), StatusCode::InvalidArgument);
    assert_eq!(acacia_time_set_scale(-0.1), StatusCode::InvalidArgument);
}
