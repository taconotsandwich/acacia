use acacia_app::App;
use acacia_editor_host::world_view::stages::WORLD_VIEW_APP_STAGES;
use acacia_node::NodeComponentRegistry;

/// Apply the World View stage this crate registers for its package.
fn add_animation(app: &mut App) {
    let stage = WORLD_VIEW_APP_STAGES
        .iter()
        .find(|stage| stage.package == "acacia-animation3d")
        .expect("the crate registers the package's World View stage");
    (stage.apply)(app);
}

#[test]
fn editor_viewport_registers_imported_animation_components() {
    let mut app = App::new();
    app.add_plugin(acacia_node::NodePlugin);
    add_animation(&mut app);
    let registry = app.world.get_resource::<NodeComponentRegistry>().unwrap();
    for name in ["SkeletonRef", "SkinRef", "MorphTargetRef", "Animator3D"] {
        assert!(
            registry.get_by_name(name).is_some(),
            "viewport must preserve imported animation component {name}"
        );
    }
}
