//! The renderer and feature assets the editor creates hold the defaults the
//! render packages register for them, so each compiles to what an empty one
//! does.

use acacia_binary::Table;
use acacia_editor::project::{create_data_asset, create_project_into_state};
use acacia_editor::state::EditorState;
use acacia_render::CameraSourceKind;
use acacia_render::config::{RenderFeatureConstructorRegistry, compile_authored_renderer};

fn registry() -> RenderFeatureConstructorRegistry {
    let packages = [
        "acacia-rendering",
        "acacia-rendering2d",
        "acacia-rendering3d",
        "acacia-post",
        "acacia-ui",
    ]
    .map(str::to_owned);
    acacia_runtime::render_feature_registry(&packages)
}

/// The document of a new `type_name` asset the editor creates.
fn new_asset(type_name: &str) -> Table {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path().join("project");
    let mut state = EditorState::default();
    let (_, service) = create_project_into_state(&mut state, &project_dir, None).unwrap();
    let (_, (path, _)) = create_data_asset(&service, &mut state, type_name, "New Asset").unwrap();
    toml::from_str(&std::fs::read_to_string(project_dir.join(path)).unwrap()).unwrap()
}

#[test]
fn new_renderer_features_compile_with_the_defaults_their_packages_register() {
    crate::initialize_editor_registry();
    let registry = registry();
    for descriptor in registry.descriptors() {
        let name = descriptor.asset_type();
        let seeded = new_asset(name);
        let renderer = if descriptor.serves(CameraSourceKind::Camera3D) {
            "acacia.render.renderer3d"
        } else {
            "acacia.render.renderer2d"
        };
        let renderer: Table =
            toml::from_str(&format!("type = \"{renderer}\"\nfeature_assets = [\"feature\"]\n")).unwrap();
        let minimal: Table = toml::from_str(&format!("type = \"{name}\"\n")).unwrap();
        let expected = compile_authored_renderer(&renderer, &registry, |_| Ok(minimal.clone())).unwrap();
        let actual = compile_authored_renderer(&renderer, &registry, |_| Ok(seeded.clone()))
            .unwrap_or_else(|error| panic!("a new {name} must compile with its package's defaults: {error}"));
        assert_eq!(actual.features[0].enabled, expected.features[0].enabled, "{name}");
        assert_eq!(actual.features[0].settings, expected.features[0].settings, "{name}");
    }
}

#[test]
fn a_new_renderer2d_keeps_the_default_isometric_angle_in_its_settings() {
    crate::initialize_editor_registry();
    let table = new_asset("acacia.render.renderer2d");
    let config = compile_authored_renderer(&table, &registry(), |_| unreachable!()).unwrap();
    assert_eq!(
        config.settings.get("isometric_angle"),
        Some(&acacia_binary::Value::Float(45.0))
    );
}

#[test]
fn a_new_renderer2d_keeps_the_default_pixels_per_unit_in_its_settings() {
    crate::initialize_editor_registry();
    let table = new_asset("acacia.render.renderer2d");
    let config = compile_authored_renderer(&table, &registry(), |_| unreachable!()).unwrap();
    assert_eq!(
        config.settings.get("pixels_per_unit"),
        Some(&acacia_binary::Value::Float(100.0))
    );
}

#[test]
fn a_new_renderer2d_keeps_the_default_pixel_snap_mode_and_upscale_filter_in_its_settings() {
    crate::initialize_editor_registry();
    let table = new_asset("acacia.render.renderer2d");
    let config = compile_authored_renderer(&table, &registry(), |_| unreachable!()).unwrap();
    assert_eq!(
        config.settings.get("pixel_snap_mode"),
        Some(&acacia_binary::Value::Integer(0))
    );
    assert_eq!(
        config.settings.get("upscale_filter"),
        Some(&acacia_binary::Value::Integer(0))
    );
}
