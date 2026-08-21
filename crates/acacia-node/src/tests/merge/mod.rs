use super::*;

type NodeSpec<'a> = (Uuid, &'a str, &'a [(&'a str, &'a str)]);

fn make_tree(name: &str, nodes: &[NodeSpec<'_>]) -> String {
    let node_file_id = Uuid::parse_str("00000000-0000-0000-0000-000000000001").unwrap();
    let mut s = format!(
        r#"[node_file]
id = "{}"
name = "{}"
format_version = 1
"#,
        node_file_id, name
    );

    for (uuid, node_name, props) in nodes {
        // Three-way merge is dimension-independent; author the node with whatever
        // root dimension the built engine can validate so the fixture parses in
        // every feature configuration.
        #[cfg(feature = "dimension-3d")]
        s.push_str(&format!(
            r#"
[[node]]
id = "{}"
name = "{}"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#,
            uuid, node_name
        ));
        #[cfg(not(feature = "dimension-3d"))]
        s.push_str(&format!(
            r#"
[[node]]
id = "{}"
name = "{}"
order = 0
dimension = "general"
"#,
            uuid, node_name
        ));

        for (key, value) in *props {
            s.push_str(&format!(
                r#"
[node.components.{}]
value = {}
"#,
                key, value
            ));
        }
    }

    s
}

fn uuid(n: u128) -> Uuid {
    Uuid::from_u128(n)
}

#[test]
fn different_nodes_edited_clean_merge() {
    let node_a = uuid(10);
    let node_b = uuid(20);

    let base = make_tree(
        "Base",
        &[
            (node_a, "NodeA", &[("Speed", "1.0")]),
            (node_b, "NodeB", &[("Health", "100")]),
        ],
    );

    let ours = make_tree(
        "Base",
        &[
            (node_a, "NodeA", &[("Speed", "2.0")]),
            (node_b, "NodeB", &[("Health", "100")]),
        ],
    );

    let theirs = make_tree(
        "Base",
        &[
            (node_a, "NodeA", &[("Speed", "1.0")]),
            (node_b, "NodeB", &[("Health", "75")]),
        ],
    );

    let result = three_way_merge(&base, &ours, &theirs);
    assert!(matches!(result, MergeResult::Clean(_)));
}

#[test]
fn same_node_different_properties_clean_merge() {
    let node_a = uuid(10);

    let base = make_tree("Base", &[(node_a, "NodeA", &[("Speed", "1.0")])]);

    let ours = make_tree("Base", &[(node_a, "NodeA_renamed", &[("Speed", "1.0")])]);

    let theirs = make_tree("Base", &[(node_a, "NodeA", &[("Speed", "2.0")])]);

    let result = three_way_merge(&base, &ours, &theirs);
    assert!(matches!(result, MergeResult::Clean(_)));
}

#[test]
fn same_property_different_values_conflict() {
    let node_a = uuid(10);

    let base = make_tree("Base", &[(node_a, "NodeA", &[("Speed", "1.0")])]);

    let ours = make_tree("Base", &[(node_a, "NodeA", &[("Speed", "2.0")])]);

    let theirs = make_tree("Base", &[(node_a, "NodeA", &[("Speed", "3.0")])]);

    let result = three_way_merge(&base, &ours, &theirs);
    assert!(matches!(result, MergeResult::Conflict(_)));

    // Verify git-standard conflict markers are present.
    if let MergeResult::Conflict(s) = &result {
        assert!(s.contains("<<<<<<< ours"), "missing <<<<<<< ours marker");
        assert!(s.contains("======="), "missing ======= marker");
        assert!(
            s.contains(">>>>>>> theirs"),
            "missing >>>>>>> theirs marker"
        );
    }
}

#[test]
fn node_added_and_different_deleted_clean() {
    let node_a = uuid(10);
    let node_b = uuid(20);
    let node_c = uuid(30);

    let base = make_tree("Base", &[(node_a, "NodeA", &[]), (node_b, "NodeB", &[])]);

    let ours = make_tree(
        "Base",
        &[
            (node_a, "NodeA", &[]),
            (node_b, "NodeB", &[]),
            (node_c, "NodeC", &[]),
        ],
    );

    // Theirs removes node_b (not present).
    let theirs = make_tree("Base", &[(node_a, "NodeA", &[])]);

    let result = three_way_merge(&base, &ours, &theirs);
    assert!(matches!(result, MergeResult::Clean(_)));
}

#[test]
fn node_deleted_and_modified_conflict() {
    let node_a = uuid(10);
    let node_b = uuid(20);

    let base = make_tree(
        "Base",
        &[
            (node_a, "NodeA", &[]),
            (node_b, "NodeB", &[("Speed", "1.0")]),
        ],
    );

    // Ours: delete node_b.
    let ours = make_tree("Base", &[(node_a, "NodeA", &[])]);

    // Theirs: modify node_b.
    let theirs = make_tree(
        "Base",
        &[
            (node_a, "NodeA", &[]),
            (node_b, "NodeB", &[("Speed", "5.0")]),
        ],
    );

    let result = three_way_merge(&base, &ours, &theirs);
    assert!(matches!(result, MergeResult::Conflict(_)));

    // Verify git-standard conflict markers are present.
    if let MergeResult::Conflict(s) = &result {
        assert!(s.contains("<<<<<<< ours"), "missing <<<<<<< ours marker");
        assert!(s.contains("======="), "missing ======= marker");
        assert!(
            s.contains(">>>>>>> theirs"),
            "missing >>>>>>> theirs marker"
        );
    }
}

#[test]
fn clean_merged_output_is_valid_toml() {
    let node_a = uuid(10);
    let node_b = uuid(20);

    let base = make_tree(
        "Base",
        &[
            (node_a, "NodeA", &[("Speed", "1.0")]),
            (node_b, "NodeB", &[("Health", "100")]),
        ],
    );

    let ours = make_tree(
        "Base",
        &[
            (node_a, "NodeA", &[("Speed", "2.0")]),
            (node_b, "NodeB", &[("Health", "100")]),
        ],
    );

    let theirs = make_tree(
        "Base",
        &[
            (node_a, "NodeA", &[("Speed", "1.0")]),
            (node_b, "NodeB", &[("Health", "75")]),
        ],
    );

    let result = three_way_merge(&base, &ours, &theirs);
    match result {
        MergeResult::Clean(s) => {
            let parsed: Result<acacia_binary::Value, _> = toml::from_str(&s);
            assert!(
                parsed.is_ok(),
                "clean merged output is not valid TOML: {}",
                s
            );
        }
        MergeResult::Conflict(_) => {
            panic!("expected clean merge for non-conflicting edits");
        }
    }
}

#[test]
fn conflict_output_contains_git_markers_not_toml_keys() {
    let node_a = uuid(10);

    let base = make_tree("Base", &[(node_a, "NodeA", &[("Speed", "1.0")])]);
    let ours = make_tree("Base", &[(node_a, "NodeA", &[("Speed", "2.0")])]);
    let theirs = make_tree("Base", &[(node_a, "NodeA", &[("Speed", "3.0")])]);

    let result = three_way_merge(&base, &ours, &theirs);
    if let MergeResult::Conflict(s) = &result {
        // Must NOT contain old TOML-native conflict keys.
        assert!(
            !s.contains("_conflict"),
            "output must not contain _conflict keys"
        );
        assert!(
            !s.contains("_conflict_ours"),
            "output must not contain _conflict_ours keys"
        );
        assert!(
            !s.contains("_conflict_theirs"),
            "output must not contain _conflict_theirs keys"
        );

        // Must contain git-standard markers.
        assert!(s.contains("<<<<<<< ours"));
        assert!(s.contains("======="));
        assert!(s.contains(">>>>>>> theirs"));
    } else {
        panic!("expected conflict");
    }
}
