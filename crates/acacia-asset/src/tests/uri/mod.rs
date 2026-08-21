use super::*;

#[test]
fn project_key_round_trips() {
    let key = AssetKey::project("textures/grass.png").unwrap();
    assert_eq!(key.as_str(), "project://assets/textures/grass.png");
    assert_eq!(key.scheme(), "project");
    assert_eq!(key.path_without_scheme(), "assets/textures/grass.png");
}

#[test]
fn parser_rejects_noncanonical_project_spellings() {
    let from_constructor = AssetKey::project("/textures\\rock.png").unwrap();
    assert_eq!(
        from_constructor.as_str(),
        "project://assets/textures/rock.png"
    );
    assert!(matches!(
        AssetKey::parse("project://assets/./textures//rock.png"),
        Err(AssetUriError::NonCanonical(_))
    ));
}

#[test]
fn package_key_extracts_package_name() {
    let key = AssetKey::package("pixel-fx", "effects/bloom.wgsl").unwrap();
    assert_eq!(key.as_str(), "pkg://pixel-fx/effects/bloom.wgsl");
    assert_eq!(key.package_name(), Some("pixel-fx"));
    assert_eq!(key.path_without_scheme(), "pixel-fx/effects/bloom.wgsl");
}

#[test]
fn subasset_fragment_is_preserved() {
    let key = AssetKey::project("assets/model.glb")
        .unwrap()
        .with_subasset("mesh/Main")
        .unwrap();
    assert_eq!(key.as_str(), "project://assets/model.glb#mesh/Main");
    assert_eq!(key.fragment(), Some("mesh/Main"));
}

#[test]
fn subasset_fragment_rejects_traversal() {
    let result = AssetKey::project("assets/model.glb")
        .unwrap()
        .with_subasset("../secret");
    assert!(matches!(result, Err(AssetUriError::PathTraversal(_))));
}

#[test]
fn deterministic_id_is_stable() {
    let key = AssetKey::package("pixel-fx", "effects/bloom.wgsl").unwrap();
    assert_eq!(key.deterministic_id(), key.deterministic_id());
}

#[test]
fn rejects_path_traversal() {
    let result = AssetKey::parse("project://assets/../secret.txt");
    assert!(matches!(result, Err(AssetUriError::PathTraversal(_))));
}

#[test]
#[cfg(feature = "std")]
fn resolves_new_project_uri() {
    let root = Path::new("/home/user/my_project");
    let result = resolve_assets_uri(root, "project://assets/textures/grass.png").unwrap();
    assert_eq!(
        result,
        PathBuf::from("/home/user/my_project/assets/textures/grass.png")
    );
}

#[test]
#[cfg(feature = "std")]
fn rejects_legacy_assets_uri() {
    let root = Path::new("/home/user/my_project");
    assert!(resolve_assets_uri(root, "assets://textures/grass.png").is_err());
}
