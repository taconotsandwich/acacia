//! The manifest a package selection builds: each package brings its own
//! components and nothing from the packages it does not depend on.

use super::*;

#[cfg(feature = "editor-package-acacia-ui")]
#[test]
fn package_filtered_manifest_keeps_ui_general_without_dimension_rendering() {
    let packages = acacia_engine_packages::resolve_engine_packages(["acacia-ui"]).unwrap();
    let manifest = build_builtin_manifest_for_packages(&packages);

    component(&manifest, "UiCanvas");
    assert!(component_opt(&manifest, "Camera2D").is_none());
    assert!(component_opt(&manifest, "Camera3D").is_none());
    assert!(component_opt(&manifest, "SpriteRenderer").is_none());
    assert!(component_opt(&manifest, "MeshRenderer3D").is_none());
}

#[cfg(all(
    feature = "editor-package-acacia-animation2d",
    feature = "editor-package-acacia-rendering3d",
    feature = "editor-package-acacia-ui"
))]
#[test]
fn package_filtered_manifest_separates_2d_and_3d_rendering() {
    let packages = acacia_engine_packages::resolve_engine_packages(["acacia-rendering2d", "acacia-ui"]).unwrap();
    let manifest = build_builtin_manifest_for_packages(&packages);

    component(&manifest, "Camera2D");
    component(&manifest, "SpriteRenderer");
    component(&manifest, "UiCanvas");
    assert!(component_opt(&manifest, "Animator2D").is_none());
    assert!(component_opt(&manifest, "Camera3D").is_none());
    assert!(component_opt(&manifest, "MeshRenderer3D").is_none());

    let packages = acacia_engine_packages::resolve_engine_packages(["acacia-animation2d"]).unwrap();
    let manifest = build_builtin_manifest_for_packages(&packages);

    component(&manifest, "Camera2D");
    component(&manifest, "SpriteRenderer");
    component(&manifest, "Animator2D");

    let packages = acacia_engine_packages::resolve_engine_packages(["acacia-rendering3d", "acacia-ui"]).unwrap();
    let manifest = build_builtin_manifest_for_packages(&packages);

    component(&manifest, "Camera3D");
    component(&manifest, "MeshRenderer3D");
    component(&manifest, "UiCanvas");
    assert!(component_opt(&manifest, "Camera2D").is_none());
    assert!(component_opt(&manifest, "SpriteRenderer").is_none());
}

#[cfg(feature = "editor-package-acacia-terrain3d")]
#[test]
fn package_filtered_manifest_requires_explicit_terrain_package() {
    let packages = acacia_engine_packages::resolve_engine_packages(["acacia-rendering3d"]).unwrap();
    let manifest = build_builtin_manifest_for_packages(&packages);

    component(&manifest, "Camera3D");
    assert!(component_opt(&manifest, "Terrain3D").is_none());

    let packages = acacia_engine_packages::resolve_engine_packages(["acacia-terrain3d"]).unwrap();
    let manifest = build_builtin_manifest_for_packages(&packages);

    component(&manifest, "Terrain3D");
    component(&manifest, "Camera3D");
}

#[cfg(feature = "editor-package-acacia-tilemap3d")]
#[test]
fn package_filtered_manifest_requires_explicit_tilemap3d_package() {
    use acacia_api_desc::FieldType;

    let packages = acacia_engine_packages::resolve_engine_packages(["acacia-rendering3d"]).unwrap();
    let manifest = build_builtin_manifest_for_packages(&packages);

    assert!(component_opt(&manifest, "Tilemap3D").is_none());

    let packages = acacia_engine_packages::resolve_engine_packages(["acacia-tilemap3d"]).unwrap();
    let manifest = build_builtin_manifest_for_packages(&packages);

    component(&manifest, "Camera3D");
    assert!(component_opt(&manifest, "Tilemap2D").is_none());
    let tilemap = component(&manifest, "Tilemap3D");
    for (name, asset_type) in [
        ("Tileset", "acacia.tilemap.tileset3d"),
        ("TileData", "acacia.tilemap.tiledata3d"),
    ] {
        match &field(tilemap, name).ty {
            FieldType::AssetRef {
                asset_type: Some(reference),
            } => assert_eq!(reference.key.as_str(), asset_type, "Tilemap3D.{name}"),
            other => panic!("Tilemap3D.{name} should be a typed AssetRef, got {other:?}"),
        }
    }
}

#[cfg(feature = "editor-package-acacia-cloth")]
#[test]
fn package_filtered_manifest_requires_explicit_cloth_package() {
    let packages = acacia_engine_packages::resolve_engine_packages(["acacia-rendering3d"]).unwrap();
    let manifest = build_builtin_manifest_for_packages(&packages);

    assert!(component_opt(&manifest, "Cloth").is_none());

    let packages = acacia_engine_packages::resolve_engine_packages(["acacia-cloth"]).unwrap();
    let manifest = build_builtin_manifest_for_packages(&packages);

    component(&manifest, "Cloth");
    component(&manifest, "MeshRenderer3D");
    component(&manifest, "Rigidbody3D");
}

#[cfg(feature = "editor-package-acacia-environment3d")]
#[test]
fn package_filtered_manifest_requires_explicit_environment_package() {
    let packages = acacia_engine_packages::resolve_engine_packages(["acacia-rendering3d"]).unwrap();
    let manifest = build_builtin_manifest_for_packages(&packages);

    assert!(component_opt(&manifest, "Atmosphere").is_none());
    assert!(component_opt(&manifest, "SkyCubemap").is_none());
    assert!(component_opt(&manifest, "VolumetricFog").is_none());

    let packages = acacia_engine_packages::resolve_engine_packages(["acacia-environment3d"]).unwrap();
    let manifest = build_builtin_manifest_for_packages(&packages);

    component(&manifest, "Atmosphere");
    component(&manifest, "SkyCubemap");
    component(&manifest, "VolumetricFog");
    component(&manifest, "DirectionalLight3D");
    assert_eq!(component_package_id("Atmosphere"), "acacia-environment3d");
    assert_eq!(component_package_id("SkyCubemap"), "acacia-environment3d");
    assert_eq!(component_package_id("VolumetricFog"), "acacia-environment3d");
}

#[cfg(all(
    feature = "editor-package-acacia-navigation2d",
    feature = "editor-package-acacia-navigation3d"
))]
#[test]
fn package_filtered_manifest_separates_navigation_dimensions() {
    let packages = acacia_engine_packages::resolve_engine_packages(["acacia-navigation2d"]).unwrap();
    let manifest = build_builtin_manifest_for_packages(&packages);

    component(&manifest, "NavMeshAgent2D");
    assert!(component_opt(&manifest, "NavMeshAgent3D").is_none());

    let packages = acacia_engine_packages::resolve_engine_packages(["acacia-navigation3d"]).unwrap();
    let manifest = build_builtin_manifest_for_packages(&packages);

    component(&manifest, "NavMeshAgent3D");
    assert!(component_opt(&manifest, "NavMeshAgent2D").is_none());
}

#[test]
fn navigation_component_package_routes_use_terminal_dimensions() {
    for name in ["NavMeshAgent3D", "NavMeshSurface3D", "NavMeshObstacle3D"] {
        assert_eq!(component_package_id(name), "acacia-navigation3d");
    }
}
