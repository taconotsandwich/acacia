use super::*;

#[test]
fn catalog_inventory_mismatches_are_input_errors_even_in_report_only_mode() {
    let fixture = FixtureDirectory::new();
    let bound_catalog = complete_catalog();
    let inventory = completeness_inventory(&bound_catalog);
    let mut loaded_catalog = bound_catalog.clone();
    loaded_catalog.scope = "different validation CLI fixture".to_owned();
    let catalog_path = fixture.write(
        "different-catalog.json",
        &loaded_catalog.encode_json().unwrap(),
    );
    let inventory_path = fixture.write("inventory.json", &inventory.encode_json().unwrap());
    let bundle_path = fixture.write("bundle.json", &bundle(&loaded_catalog, false).encode_json());
    let invocations = [
        vec![
            "check-structure".to_owned(),
            "--inventory".to_owned(),
            path_arg(&inventory_path),
            path_arg(&catalog_path),
            "--report-only".to_owned(),
        ],
        vec![
            "run".to_owned(),
            "--scope".to_owned(),
            "host".to_owned(),
            "--inventory".to_owned(),
            path_arg(&inventory_path),
            path_arg(&catalog_path),
            path_arg(&bundle_path),
            "--report-only".to_owned(),
        ],
    ];

    for args in invocations {
        let rejected = invoke(args);
        assert_eq!(rejected.code, 2);
        assert!(rejected.stdout.is_null());
        let error = rejected.stderr.as_ref().unwrap();
        assert_eq!(error["gatePassed"], false);
        assert_eq!(error["complete"], false);
        assert_eq!(error["reportOnly"], true);
        assert!(
            error["error"]
                .as_str()
                .unwrap()
                .contains("completeness inventory is bound to catalog digest")
        );
    }
}

#[test]
fn completeness_inventory_files_must_use_exact_canonical_json() {
    let fixture = FixtureDirectory::new();
    let catalog = complete_catalog();
    let catalog_path = fixture.write("catalog.json", &catalog.encode_json().unwrap());
    let inventory = completeness_inventory(&catalog);
    let pretty = serde_json::to_string_pretty(&inventory).unwrap();
    let value = serde_json::to_value(&inventory).unwrap();
    let reordered = format!(
        "{{\"workspaceSubjects\":{},\"catalogDigest\":{},\"coverage\":{},\"configurations\":{},\"evidence\":{},\"exclusions\":{}}}",
        value["workspaceSubjects"],
        value["catalogDigest"],
        value["coverage"],
        value["configurations"],
        value["evidence"],
        value["exclusions"],
    );

    for (name, encoded) in [("pretty.json", pretty), ("reordered.json", reordered)] {
        let inventory_path = fixture.write(name, &encoded);
        let rejected = invoke(vec![
            "check-structure".to_owned(),
            "--inventory".to_owned(),
            path_arg(&inventory_path),
            path_arg(&catalog_path),
        ]);
        assert_eq!(rejected.code, 2);
        assert!(rejected.stdout.is_null());
        assert!(
            rejected.stderr.as_ref().unwrap()["error"]
                .as_str()
                .unwrap()
                .contains("not canonically encoded")
        );
    }
}
