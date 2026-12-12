use acacia_node::NODE_FILE_FORMAT as NODE_FORMAT;

use super::*;

fn valid_node_file() -> String {
    format!(
        r#"[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Tree"
format_version = {NODE_FORMAT}

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Root"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#
    )
}

#[test]
fn valid_file_is_accepted_without_rewriting_it() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("world.acacia");
    let source = valid_node_file();
    std::fs::write(&path, source.as_bytes()).unwrap();

    cmd_validate_node(&path, None).unwrap();

    assert_eq!(std::fs::read(path).unwrap(), source.as_bytes());
}

#[test]
fn invalid_file_reports_the_requested_path_label() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("staged-node");
    std::fs::write(&path, "not a node file").unwrap();

    let error = cmd_validate_node(&path, Some("assets/world.acacia")).unwrap_err();

    assert!(error.to_string().starts_with("assets/world.acacia:"));
}
