use super::{RoleAssetType, RoleAssetTypes};
use crate::{catalog, resolve_engine_packages};

const MATERIAL: &str = "acacia.material.pbrmaterial";
const MESH: &str = "acacia.mesh.mesh";
const NODE: &str = "acacia.node.nodeasset";
const SKIN: &str = "acacia.animation3d.skin";
const TEXTURE: &str = "acacia.image.texture";
const TILESET: &str = "acacia.tilemap.tileset3d";

fn role(packages: &[&str], server: bool) -> RoleAssetTypes {
    RoleAssetTypes::new(&resolve_engine_packages(packages.iter().copied()).unwrap(), server)
}

#[test]
fn a_type_belongs_to_the_roles_whose_packages_load_it() {
    let packages = ["acacia-animation3d", "acacia-rendering3d"];
    let server = role(&packages, true);
    assert_eq!(server.classify(SKIN), RoleAssetType::Kept);
    assert_eq!(server.classify(MATERIAL), RoleAssetType::OutsideRole);
    assert_eq!(server.classify(MESH), RoleAssetType::OutsideRole);
    let client = role(&packages, false);
    for type_name in [SKIN, MATERIAL, MESH] {
        assert_eq!(client.classify(type_name), RoleAssetType::Kept, "{type_name}");
    }
    for types in [server, client] {
        assert_eq!(
            types.classify(TILESET),
            RoleAssetType::NeedsPackage(vec!["acacia-tilemap3d"])
        );
        assert_eq!(types.classify("game.quest"), RoleAssetType::Kept);
    }
}

#[test]
fn a_server_drops_the_dependencies_its_packages_declare() {
    let tilemaps = role(&["acacia-tilemap3d"], true);
    for (asset_type, dependency_type) in [(TILESET, MATERIAL), (TILESET, TEXTURE), (MESH, TEXTURE), (NODE, MESH)] {
        assert!(
            tilemaps.drops_dependency(asset_type, dependency_type),
            "{asset_type} -> {dependency_type}"
        );
    }
    assert!(!tilemaps.drops_dependency(TILESET, MESH));
    assert!(!tilemaps.drops_dependency(MESH, MESH));
    assert!(role(&["acacia-animation3d"], true).drops_dependency(SKIN, MESH));
    assert!(!tilemaps.drops_dependency(SKIN, MESH), "animation3d does not run");
}

#[test]
fn only_a_node_drops_an_undeclared_dependency_outside_the_role() {
    let server = role(&["acacia-animation3d", "acacia-rendering3d"], true);
    assert!(server.drops_dependency(NODE, MATERIAL));
    assert!(!server.drops_dependency(NODE, SKIN));
    assert!(!server.drops_dependency(SKIN, MATERIAL));
    assert!(!server.drops_dependency("game.quest", MATERIAL));
    assert!(!server.drops_dependency(NODE, TILESET), "tilemap3d is disabled");
    assert!(!server.drops_dependency(NODE, "game.quest"));
}

#[test]
fn a_client_drops_no_dependency() {
    let packages: Vec<&str> = catalog()
        .iter()
        .map(|spec| spec.id)
        .filter(|id| *id != crate::REQUIRED_ENGINE_PACKAGE)
        .collect();
    let client = role(&packages, false);
    let types: Vec<&str> = catalog().iter().flat_map(|spec| spec.asset_types).copied().collect();
    for asset_type in &types {
        for dependency_type in &types {
            assert!(
                !client.drops_dependency(asset_type, dependency_type),
                "{asset_type} -> {dependency_type}"
            );
        }
    }
}
