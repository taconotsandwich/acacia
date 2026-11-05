use super::*;

#[test]
fn namespaced_key_isolation() {
    let mut project_reg = AssetRegistry::new();
    let project_id = project_reg
        .register_authored_source("assets/bloom_shader", "acacia.shader.shader")
        .unwrap();

    let mut pkg_reg = AssetRegistry::new();
    let _pkg_id = pkg_reg
        .register_authored_source("assets/bloom_shader", "acacia.shader.shader")
        .unwrap();

    merge_package_assets(&mut project_reg, "pixel-fx", &pkg_reg).unwrap();

    let project_entry = project_reg.lookup_by_path("assets/bloom_shader");
    let pkg_entry = project_reg.lookup_by_path("pkg://pixel-fx/bloom_shader");

    assert!(project_entry.is_some());
    assert!(pkg_entry.is_some());
    assert_ne!(project_entry.unwrap().id(), pkg_entry.unwrap().id());
    assert_eq!(project_entry.unwrap().id(), project_id);
}

#[test]
fn merged_package_id_is_deterministic_from_package_key() {
    let mut project_reg = AssetRegistry::new();
    let mut pkg_reg = AssetRegistry::new();
    pkg_reg
        .register_authored_source("assets/effects/bloom.wgsl", "acacia.shader.shader")
        .unwrap();

    merge_package_assets(&mut project_reg, "pixel-fx", &pkg_reg).unwrap();

    let key = AssetKey::package("pixel-fx", "effects/bloom.wgsl").unwrap();
    let entry = project_reg
        .lookup_by_path("pkg://pixel-fx/effects/bloom.wgsl")
        .unwrap();
    assert_eq!(entry.id(), key.deterministic_id());
    assert_eq!(project_reg.lookup_by_key(&key).unwrap().id(), entry.id());
}

#[test]
fn merge_does_not_overwrite_project_entries() {
    let mut project_reg = AssetRegistry::new();
    let key = AssetKey::package("pixel-fx", "custom_key").unwrap();
    let original_id = project_reg
        .register_package_asset(key.as_str(), key.clone(), "acacia.shader.shader")
        .unwrap();

    let mut pkg_reg = AssetRegistry::new();
    pkg_reg
        .register_authored_source("assets/custom_key", "acacia.shader.shader")
        .unwrap();

    merge_package_assets(&mut project_reg, "pixel-fx", &pkg_reg).unwrap();

    let entry = project_reg.lookup_by_key(&key).unwrap();
    assert_eq!(entry.id(), original_id);
}

#[test]
fn merge_multiple_packages() {
    let mut project_reg = AssetRegistry::new();

    let mut pkg_a = AssetRegistry::new();
    pkg_a
        .register_authored_source("assets/effect.wgsl", "acacia.shader.shader")
        .unwrap();

    let mut pkg_b = AssetRegistry::new();
    pkg_b
        .register_authored_source("assets/effect.wgsl", "acacia.shader.shader")
        .unwrap();

    merge_package_assets(&mut project_reg, "pkg-a", &pkg_a).unwrap();
    merge_package_assets(&mut project_reg, "pkg-b", &pkg_b).unwrap();

    assert!(
        project_reg
            .lookup_by_path("pkg://pkg-a/effect.wgsl")
            .is_some()
    );
    assert!(
        project_reg
            .lookup_by_path("pkg://pkg-b/effect.wgsl")
            .is_some()
    );
    assert_ne!(
        project_reg
            .lookup_by_path("pkg://pkg-a/effect.wgsl")
            .unwrap()
            .id(),
        project_reg
            .lookup_by_path("pkg://pkg-b/effect.wgsl")
            .unwrap()
            .id(),
    );
}

#[test]
fn empty_package_registry_no_op() {
    let mut project_reg = AssetRegistry::new();
    project_reg
        .register_authored_source("assets/existing", "acacia.loader.bytes")
        .unwrap();

    let pkg_reg = AssetRegistry::new();
    merge_package_assets(&mut project_reg, "empty-pkg", &pkg_reg).unwrap();

    assert_eq!(project_reg.all_entries().len(), 1);
}

#[test]
fn load_missing_registry_returns_empty() {
    let dir = tempfile::tempdir().unwrap();
    let reg = load_package_registry(dir.path()).unwrap();
    assert_eq!(reg.all_entries().len(), 0);
}

#[test]
fn snapshot_merged_catalog_keys() {
    let mut project_reg = AssetRegistry::new();
    project_reg
        .register_authored_source("assets/player_model", "acacia.asset.model")
        .unwrap();
    project_reg
        .register_authored_source("assets/main_world", "acacia.node.nodeasset")
        .unwrap();

    let mut pkg_reg = AssetRegistry::new();
    pkg_reg
        .register_authored_source("assets/bloom_shader", "acacia.shader.shader")
        .unwrap();
    pkg_reg
        .register_authored_source("assets/vignette_shader", "acacia.shader.shader")
        .unwrap();

    merge_package_assets(&mut project_reg, "pixel-fx", &pkg_reg).unwrap();

    let mut keys: Vec<&str> = project_reg
        .all_entries()
        .iter()
        .map(|entry| entry.path())
        .collect();
    keys.sort();

    insta::assert_json_snapshot!("merged_catalog_keys", keys);
}

#[test]
fn cross_boundary_bare_ref_is_violation() {
    let refs = vec![("player".to_string(), "textures/hero.png".to_string())];
    let violations = validate_cross_boundary_refs("pixel-fx", &refs);
    assert_eq!(violations.len(), 1);
    assert!(violations[0].reason.contains("pixel-fx"));
}

#[test]
fn cross_boundary_namespaced_ref_is_rejected() {
    let refs = vec![
        (
            "player".to_string(),
            "pixel-fx::textures/hero.png".to_string(),
        ),
        (
            "player".to_string(),
            "other-pkg::shared/effect.wgsl".to_string(),
        ),
    ];
    let violations = validate_cross_boundary_refs("pixel-fx", &refs);
    assert_eq!(violations.len(), 2);
}

#[test]
fn cross_boundary_assets_scheme_is_rejected() {
    let refs = vec![("player".to_string(), "assets://meshes/cube.glb".to_string())];
    let violations = validate_cross_boundary_refs("pixel-fx", &refs);
    assert_eq!(violations.len(), 1);
}

#[test]
fn cross_boundary_canonical_package_refs_are_ok() {
    let refs = vec![
        (
            "player".to_string(),
            "pkg://pixel-fx/textures/hero.png".to_string(),
        ),
        ("player".to_string(), "builtin://meshes/cube".to_string()),
    ];
    let violations = validate_cross_boundary_refs("pixel-fx", &refs);
    assert!(violations.is_empty());
}

#[test]
fn cross_boundary_empty_ref_is_ok() {
    let refs = vec![("player".to_string(), String::new())];
    let violations = validate_cross_boundary_refs("pixel-fx", &refs);
    assert!(violations.is_empty());
}

#[test]
fn extract_refs_from_components() {
    let mut components = acacia_binary::Table::new();
    let mut mesh_renderer = acacia_binary::Table::new();
    mesh_renderer.insert(
        "mesh".to_string(),
        acacia_binary::Value::String("meshes/hero.glb".to_string()),
    );
    mesh_renderer.insert("enabled".to_string(), acacia_binary::Value::Boolean(true));
    components.insert(
        "MeshRenderer3D".to_string(),
        acacia_binary::Value::Table(mesh_renderer),
    );

    let refs = extract_asset_refs_from_node("player", &components);
    assert_eq!(refs.len(), 1);
    assert_eq!(refs[0].1, "meshes/hero.glb");
}
