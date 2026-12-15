use std::collections::BTreeMap;

use super::{domain_table_exports, parse_package_ffi_unmodeled_exports};

#[test]
fn domain_export_table_is_read_from_the_owning_crate() {
    let root = acacia_bindgen::api_sources::workspace_root();

    let terrain = domain_table_exports(&root, "acacia_terrain3d_ffi").expect("read the terrain table");
    assert!(
        terrain.contains(&"acacia_terrain3d_create_tile".to_owned()),
        "{terrain:#?}"
    );
    assert!(
        terrain.contains(&"acacia_terrain3d_editor_add_height".to_owned()),
        "an entry carrying a cfg attribute is still an export: {terrain:#?}"
    );
    assert!(
        terrain.iter().all(|export| export.starts_with("acacia_")),
        "{terrain:#?}"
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
    let root = acacia_bindgen::api_sources::workspace_root();
    let modeled = BTreeMap::from([("acacia_audio_play".to_owned(), 1)]);
    let mut exports = BTreeMap::new();
    parse_package_ffi_unmodeled_exports(&root, &modeled, &mut exports).expect("parse package_ffi unmodeled exports");

    assert!(!exports.contains_key("acacia_audio_play"));
    assert!(exports.contains_key("acacia_test_world_install"));
}
