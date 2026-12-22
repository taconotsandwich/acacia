#[path = "fixtures/tween.rs"]
mod script_fixture;
use crate::rust_scripts::{run_native_boot_attach, wire_native_rust_scripts};
use acacia_ecs::transform3d::Transform3D;
use acacia_script_fields::PendingScriptFields;
use acacia_tween::{Tween, TweenPlugin};

#[test]
fn a_script_starts_a_tween_through_the_tween_resource() {
    let _guard = super::fixtures::lock_fixtures();
    let mut app = super::fixture_app();
    app.add_plugin(TweenPlugin::default());
    app.world.register_component::<Transform3D>("Transform3D");
    wire_native_rust_scripts(&mut app).unwrap();
    PendingScriptFields::register(&mut app.world);
    let entity = super::author(&mut app, "acacia_runtime::TweenProbe", &[]);
    app.world.add_component(entity, Transform3D::identity());
    run_native_boot_attach(&mut app).unwrap();
    app.run_once();
    app.run_once();
    assert_eq!(app.world.resource::<Tween>().active_count(), 1);
    assert_eq!(TweenPlugin::get_statistics(&app.world).live_tweens, 1);
}
