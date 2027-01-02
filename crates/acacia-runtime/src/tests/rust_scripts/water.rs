#[path = "fixtures/water.rs"]
mod script_fixture;
use acacia_core::engine::EntityBits;
use acacia_core::{Entity, Vector2};
use std::sync::atomic::Ordering;

use crate::rust_scripts::{run_native_boot_attach, wire_native_rust_scripts};
use acacia_script_fields::PendingScriptFields;
use acacia_water::engine::water_place;
use acacia_water::{Water, WaterKind, WaterSurface};
use glam::Vec3;

#[test]
fn a_script_samples_the_water_through_the_water_resource() {
    let _guard = super::fixtures::lock_fixtures();
    let mut app = super::fixture_app();
    let lake = WaterSurface::default()
        .with_kind(WaterKind::Lake)
        .with_wind_speed(0.0)
        .unwrap()
        .with_footprint(Vector2::splat(10.0))
        .unwrap();
    let mut water = Water::default();
    water_place(&mut water, [(Entity::new(1, 0), &lake, Vec3::Y * 2.0)], 0.0);
    app.add_resource(water);
    wire_native_rust_scripts(&mut app).unwrap();
    PendingScriptFields::register(&mut app.world);
    super::author(&mut app, "acacia_runtime::WaterProbe", &[]);
    run_native_boot_attach(&mut app).unwrap();
    app.run_once();
    assert_eq!(script_fixture::WET.load(Ordering::SeqCst), 1);
}
