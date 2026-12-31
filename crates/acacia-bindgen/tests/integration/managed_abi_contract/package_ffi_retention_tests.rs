use std::collections::BTreeMap;
use std::fs;

use super::{domain_table_exports, parse_package_ffi_unmodeled_exports, unretained_domain_ffi_export_crates};

#[test]
fn domain_export_table_is_read_from_the_owning_crate() {
    let root = crate::checkout::workspace_root();

    let terrain = domain_table_exports(&root, "acacia_terrain3d_ffi").expect("read the terrain table");
    assert!(
        terrain.contains(&"acacia_terrain3d_create_tile".to_owned()),
        "{terrain:#?}"
    );
    assert!(
        terrain.iter().all(|export| export.starts_with("acacia_")),
        "{terrain:#?}"
    );

    let window = domain_table_exports(&root, "acacia_window_ffi").expect("read the window table");
    assert!(
        window.contains(&"acacia_test_window_backend_install".to_owned()),
        "an entry carrying a cfg attribute is still an export: {window:#?}"
    );

    let tween = domain_table_exports(&root, "acacia_tween_ffi").expect("read the tween table");
    assert!(tween.contains(&"acacia_tween_init".to_owned()), "{tween:#?}");
    assert!(
        !tween.iter().any(|export| terrain.contains(export)),
        "each crate's table is read from its own source"
    );

    for (module, expected) in [
        ("acacia_absent_crate::ffi", "has no source at"),
        ("acacia_bindgen::api_sources", "declares no domain_ffi_exports! table"),
    ] {
        let error = domain_table_exports(&root, module).expect_err("a module without a domain table must fail closed");
        assert!(error.contains(expected), "{error}");
    }
}

#[test]
fn package_ffi_unmodeled_exports_skips_modeled_symbols_and_retains_fixtures() {
    let root = crate::checkout::workspace_root();
    let modeled = BTreeMap::from([("acacia_audio_play".to_owned(), 1)]);
    let mut exports = BTreeMap::new();
    parse_package_ffi_unmodeled_exports(&root, &modeled, &mut exports).expect("parse package_ffi unmodeled exports");

    assert!(!exports.contains_key("acacia_audio_play"));
    assert!(exports.contains_key("acacia_nav3d_tiled_bake_test_grid_tile"));
}

#[test]
fn every_domain_ffi_export_table_crate_retains_its_exports() {
    let root = crate::checkout::workspace_root();
    let unretained = unretained_domain_ffi_export_crates(&root).expect("scan package FFI crates for domain retention");
    assert!(
        unretained.is_empty(),
        "crates declaring domain_ffi_exports! without calling retain_domain_ffi_exports(): {unretained:?}"
    );
}

#[test]
fn domain_export_retention_scan_ignores_commented_retain_calls() {
    let temp = tempfile::tempdir().expect("create temporary workspace root");
    let root = temp.path();

    let runtime = root.join("crates/acacia-runtime/src");
    fs::create_dir_all(&runtime).expect("create runtime src");
    fs::write(
        runtime.join("package_ffi.rs"),
        "pub fn register() { acacia_retained_ffi::register(); acacia_unretained_ffi::register(); }\n",
    )
    .expect("write package_ffi.rs");

    let retained = root.join("crates/acacia-retained-ffi/src");
    fs::create_dir_all(&retained).expect("create retained crate");
    fs::write(
        retained.join("lib.rs"),
        "acacia_scripting_core::domain_ffi_exports! {}\npub fn register() { retain_domain_ffi_exports(); }\n",
    )
    .expect("write retained lib.rs");

    let unretained = root.join("crates/acacia-unretained-ffi/src");
    fs::create_dir_all(&unretained).expect("create unretained crate");
    fs::write(
        unretained.join("lib.rs"),
        "// retain_domain_ffi_exports();\nacacia_scripting_core::domain_ffi_exports! {}\npub fn register() {}\n",
    )
    .expect("write unretained lib.rs");

    assert_eq!(
        unretained_domain_ffi_export_crates(root).expect("scan fixture crates"),
        vec!["acacia-unretained-ffi".to_owned()]
    );
}
