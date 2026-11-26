use super::{domain_table_exports, parse_supplemental_retention};

/// A lookup for sources that retain no domain table at all.
fn no_domain_tables(module: &str) -> Result<Vec<String>, String> {
    Err(format!("unregistered domain table {module}"))
}

/// One demonstration table, so the parser's own contract does not depend on
/// which domains happen to own a table today.
fn demo_domain_tables(module: &str) -> Result<Vec<String>, String> {
    match module {
        "acacia_demo::ffi" => Ok(vec![
            "acacia_demo_first".to_owned(),
            "acacia_demo_second".to_owned(),
        ]),
        "acacia_demo::empty" => Ok(Vec::new()),
        "acacia_demo::foreign" => Ok(vec!["demo_unprefixed".to_owned()]),
        other => Err(format!("unregistered domain table {other}")),
    }
}

#[test]
fn supplemental_parser_handles_multiline_paths_and_rejects_truncation() {
    let valid = "retain!(crate::ffi::acacia_first);\nretain!(\n crate::ffi::acacia_second\n);\n";
    let parsed =
        parse_supplemental_retention(valid, &no_domain_tables).expect("parse valid retention");
    assert_eq!(parsed["acacia_first"], vec![1]);
    assert_eq!(parsed["acacia_second"], vec![2]);

    let error =
        parse_supplemental_retention("retain!(crate::ffi::acacia_first)", &no_domain_tables)
            .expect_err("missing semicolon must fail closed");
    assert!(error.contains("no semicolon"), "{error}");

    let error = parse_supplemental_retention("retain!(crate::ffi::helper);\n", &no_domain_tables)
        .expect_err("a non-Acacia last segment is neither a symbol nor the domain entry point");
    assert!(error.contains("non-Acacia symbol helper"), "{error}");
}

#[test]
fn supplemental_parser_ignores_retain_markers_outside_code() {
    let source = concat!(
        "// retain!(acacia_ghost::ffi::acacia_line_comment);\n",
        "/* retain!(acacia_ghost::ffi::acacia_block_comment); */\n",
        "//! retain!(acacia_ghost::ffi::retain_domain_ffi_exports);\n",
        "const SAMPLE: &str = \"retain!(acacia_ghost::ffi::acacia_quoted);\";\n",
        "other_retain!(acacia_ghost::ffi::acacia_other_macro);\n",
        "retain!(acacia_owner::ffi::acacia_retained);\n",
    );
    let parsed = parse_supplemental_retention(source, &no_domain_tables)
        .expect("parse retention with documented and quoted markers");
    assert_eq!(
        parsed.keys().collect::<Vec<_>>(),
        ["acacia_retained"],
        "only compiled retain! invocations retain a symbol: {parsed:#?}"
    );
    assert_eq!(
        parsed["acacia_retained"],
        vec![6],
        "blanking must not move the reported line"
    );

    for (source, expected) in [
        (
            "/* retain!(acacia_a::ffi::acacia_x);\nretain!(acacia_a::ffi::acacia_y);\n",
            "unterminated block comment",
        ),
        (
            "const SAMPLE: &str = \"retain!(acacia_a::ffi::acacia_x);\nretain!(acacia_a::ffi::acacia_y);\n",
            "unterminated string literal",
        ),
    ] {
        let error = parse_supplemental_retention(source, &no_domain_tables)
            .expect_err("an unterminated comment or literal must fail closed");
        assert!(error.contains(expected), "{error}");
    }
}

#[test]
fn supplemental_parser_expands_a_retained_domain_export_table() {
    let table = "retain!(acacia_demo::ffi::retain_domain_ffi_exports);\n";
    let parsed = parse_supplemental_retention(table, &demo_domain_tables)
        .expect("parse a retained domain table");
    assert_eq!(
        parsed.keys().collect::<Vec<_>>(),
        ["acacia_demo_first", "acacia_demo_second"]
    );
    assert_eq!(parsed["acacia_demo_first"], vec![1]);
    assert_eq!(parsed["acacia_demo_second"], vec![1]);

    let both = concat!(
        "retain!(acacia_demo::ffi::acacia_demo_first);\n",
        "retain!(acacia_demo::ffi::retain_domain_ffi_exports);\n",
    );
    let parsed = parse_supplemental_retention(both, &demo_domain_tables)
        .expect("parse a symbol retained twice over");
    assert_eq!(
        parsed["acacia_demo_first"],
        vec![1, 2],
        "a symbol retained by hand and by its domain table keeps both lines"
    );
    assert_eq!(parsed["acacia_demo_second"], vec![2]);

    for (source, expected) in [
        (
            "retain!(acacia_absent::ffi::retain_domain_ffi_exports);\n",
            "unregistered domain table acacia_absent::ffi",
        ),
        (
            "retain!(acacia_demo::empty::retain_domain_ffi_exports);\n",
            "empty domain table acacia_demo::empty",
        ),
        (
            "retain!(acacia_demo::foreign::retain_domain_ffi_exports);\n",
            "non-Acacia symbol demo_unprefixed",
        ),
        (
            "retain!(demo::ffi::retain_domain_ffi_exports);\n",
            "non-Acacia crate demo",
        ),
    ] {
        let error = parse_supplemental_retention(source, &demo_domain_tables)
            .expect_err("an unresolvable domain table must fail closed");
        assert!(error.contains(expected), "{error}");
    }
}

#[test]
fn domain_export_table_is_read_from_the_owning_crate() {
    let root = acacia_bindgen::api_sources::workspace_root();

    let terrain =
        domain_table_exports(&root, "acacia_terrain3d_ffi").expect("read the terrain table");
    assert!(
        terrain.contains(&"acacia_terrain_create_tile".to_owned()),
        "{terrain:#?}"
    );
    assert!(
        terrain.contains(&"acacia_terrain_editor_add_height".to_owned()),
        "an entry carrying a cfg attribute is still an export: {terrain:#?}"
    );
    assert!(
        terrain.iter().all(|export| export.starts_with("acacia_")),
        "{terrain:#?}"
    );

    let tween = domain_table_exports(&root, "acacia_tween::ffi").expect("read the tween table");
    assert!(
        tween.contains(&"acacia_tween_init".to_owned()),
        "{tween:#?}"
    );
    assert!(
        !tween.iter().any(|export| terrain.contains(export)),
        "each crate's table is read from its own source"
    );

    for (module, expected) in [
        ("acacia_absent_crate::ffi", "has no source at"),
        (
            "acacia_bindgen::api_sources",
            "declares no domain_ffi_exports! table",
        ),
    ] {
        let error = domain_table_exports(&root, module)
            .expect_err("a module without a domain table must fail closed");
        assert!(error.contains(expected), "{error}");
    }
}
