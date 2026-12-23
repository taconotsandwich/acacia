use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use super::super::facade_modules::{FacadeScriptUses, check, check_workspace, dependency_packages, facade_script_uses};
use super::super::script_module::{ScriptModuleInfo, discover_script_crates};

const FACADE: &str = r#"
pub use acacia_app::script as app;
pub use acacia_cloth_runtime::script as cloth;
pub use acacia_tilemap::script::tilemap2d;

pub mod rendering3d {
    pub use acacia_app::script::ColorSpace;
    pub use acacia_render3d::script::{Camera3D, MeshRenderer};
    pub use glam::Vec3;
}

pub mod editor {
    pub mod windows {
        pub use acacia_editor_rs::script::{EditorWindow, nested::WindowHandle};
    }
}

#[doc(hidden)]
pub mod __private {
    pub use acacia_script_rs::__private as script;
}
"#;

fn script_crate(package: &str, names: &[&str]) -> ScriptModuleInfo {
    ScriptModuleInfo {
        package: package.to_owned(),
        crate_dir: package.to_owned(),
        exported_names: names.iter().map(|name| (*name).to_owned()).collect(),
        foreign_sources: BTreeMap::new(),
    }
}

fn names(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|item| (*item).to_owned()).collect()
}

#[test]
fn facade_uses_separate_whole_modules_from_items_listed_by_name() {
    let uses = facade_script_uses(FACADE).expect("facade parses");
    assert_eq!(uses.whole, names(&["acacia_app", "acacia_cloth_runtime"]));
    assert_eq!(
        uses.listed,
        BTreeMap::from([
            ("acacia_app".to_owned(), names(&["ColorSpace"])),
            ("acacia_editor_rs".to_owned(), names(&["EditorWindow", "WindowHandle"])),
            ("acacia_render3d".to_owned(), names(&["Camera3D", "MeshRenderer"])),
        ])
    );
}

#[test]
fn an_item_a_by_name_list_leaves_out_is_a_violation() {
    let uses = facade_script_uses(FACADE).expect("facade parses");
    let crates = [
        script_crate("acacia-app", &["ColorSpace", "Time"]),
        script_crate(
            "acacia-render3d",
            &["Camera3D", "MaterialId", "MeshRenderer", "ProjectionType"],
        ),
        script_crate("acacia-editor-rs", &["EditorWindow", "WindowHandle"]),
    ];
    let violations = check(&uses, &BTreeMap::new(), &crates);
    let subjects: Vec<&str> = violations.iter().map(|violation| violation.subject.as_str()).collect();
    assert_eq!(
        subjects,
        [
            "acacia-render3d::script::MaterialId",
            "acacia-render3d::script::ProjectionType"
        ],
        "a whole module (acacia-app) carries its items; a full list (acacia-editor-rs) passes"
    );
}

#[test]
fn a_renamed_dependency_is_checked_against_its_package() {
    let packages = dependency_packages(
        "[dependencies]\nacacia-cloth-runtime = { package = \"acacia-cloth\", path = \"../acacia-cloth\" }\n\
         acacia-render3d = { path = \"../acacia-render3d\" }\n",
    )
    .expect("manifest parses");
    assert_eq!(packages["acacia_cloth_runtime"], "acacia-cloth");
    assert_eq!(packages["acacia_render3d"], "acacia-render3d");

    let uses = FacadeScriptUses {
        whole: BTreeSet::new(),
        listed: BTreeMap::from([("acacia_cloth_runtime".to_owned(), names(&["Cloth"]))]),
    };
    let violations = check(
        &uses,
        &packages,
        &[script_crate("acacia-cloth", &["Cloth", "ClothCollider"])],
    );
    assert_eq!(violations.len(), 1, "{violations:?}");
    assert_eq!(violations[0].subject, "acacia-cloth::script::ClothCollider");
}

#[test]
fn the_facade_carries_every_script_item_its_modules_list_from() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let script_crates = discover_script_crates(&root).expect("discover script crates");
    let violations = check_workspace(&root, &script_crates).expect("check the facade");
    assert!(
        violations.is_empty(),
        "{}",
        violations
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("\n")
    );
}
