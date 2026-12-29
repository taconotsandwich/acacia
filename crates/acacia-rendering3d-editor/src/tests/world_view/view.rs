use acacia_app::App;
use acacia_editor_protocol::viewport::{GizmoIconComponent, GizmoKind};
use acacia_light3d::LightPlugin3D;
use acacia_node::{NodeComponent, NodeComponentRegistry, NodePlugin};
use acacia_render3d::Camera3D;

/// The components the scene view marks with the icon of `kind`, in the
/// order the package marks them.
fn marked(kind: GizmoKind) -> Vec<&'static str> {
    crate::initialize_editor_registry();
    acacia_editor_protocol::editor_registry()
        .entries::<GizmoIconComponent>()
        .iter()
        .filter(|icon| icon.kind == kind)
        .map(|icon| icon.component)
        .collect()
}

#[test]
fn every_3d_light_and_camera_is_marked_with_its_icon() {
    let mut app = App::new();
    app.add_plugin(NodePlugin);
    app.add_plugin(LightPlugin3D);
    let registry = app
        .world
        .remove_resource::<NodeComponentRegistry>()
        .expect("the node plugin's registry");
    let lights = [
        "PointLight3D",
        "SpotLight3D",
        "DirectionalLight3D",
        "RectLight",
        "DiscLight",
    ]
    .map(|name| {
        registry
            .get_by_name(name)
            .unwrap_or_else(|| panic!("{name} is a light the plugin registers"))
            .component_descriptor
            .key
            .as_str()
            .to_owned()
    });

    assert_eq!(marked(GizmoKind::Light), lights);
    assert_eq!(marked(GizmoKind::Camera), [<Camera3D as NodeComponent>::DESCRIPTOR_KEY]);
    assert!(
        marked(GizmoKind::Audio).is_empty(),
        "audio sources belong to the audio package"
    );
}
