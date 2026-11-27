use super::*;
use acacia_node::NodeComponentRegistry;

#[cfg(feature = "editor-package-acacia-animation3d")]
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
