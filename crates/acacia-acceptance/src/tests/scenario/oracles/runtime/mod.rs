use acacia_node::NODE_FILE_FORMAT as NODE_FORMAT;

use acacia_node::parse_node_file;

use super::{project_complete_node_file, project_named_3d_node, project_world_roots};

#[test]
fn transform_projection_distinguishes_positive_and_negative_zero() {
    let positive_world = world_with_position("0.0");
    let negative_world = world_with_position("-0.0");

    let positive = project_named_3d_node(&positive_world, "Root").unwrap();
    let negative = project_named_3d_node(&negative_world, "Root").unwrap();

    assert_ne!(positive, negative);
    assert_eq!(positive.transform().position_bits()[0], 0.0_f32.to_bits());
    assert_eq!(negative.transform().position_bits()[0], (-0.0_f32).to_bits());
    assert_ne!(
        project_complete_node_file(&positive_world).unwrap(),
        project_complete_node_file(&negative_world).unwrap()
    );
}

#[test]
fn roots_are_fixture_specific_and_preserve_source_order() {
    let world = parse_node_file(&format!(
        r#"
[node_file]
id = "3eab85aa-baf0-48e5-95ad-65d7f8816ed7"
name = "main"
format_version = {NODE_FORMAT}

[[node]]
id = "0c1ce500-786f-49e8-b572-728ac98b2c3f"
name = "First"
dimension = "3d"

[[node]]
id = "730b7d2e-7476-470a-87f5-525f75d12bcf"
name = "Second"
dimension = "3d"
"#
    ))
    .unwrap();

    let projection = project_world_roots(&world);

    assert_eq!(projection.world_name(), "main");
    assert_eq!(projection.roots().len(), 2);
    assert_eq!(projection.roots()[0].source_index(), 0);
    assert_eq!(projection.roots()[0].name(), "First");
    assert_eq!(projection.roots()[1].source_index(), 1);
    assert_eq!(projection.roots()[1].name(), "Second");
}

#[test]
fn named_projection_rejects_missing_duplicate_and_non_3d_nodes() {
    let single = world_with_position("0.0");
    let missing = project_named_3d_node(&single, "Missing").unwrap_err();
    assert!(missing.contains("no node named `Missing`"), "{missing}");

    let duplicate = parse_node_file(&format!(
        r#"
[node_file]
id = "3eab85aa-baf0-48e5-95ad-65d7f8816ed7"
name = "main"
format_version = {NODE_FORMAT}

[[node]]
id = "0c1ce500-786f-49e8-b572-728ac98b2c3f"
name = "Root"
dimension = "3d"

[[node]]
id = "730b7d2e-7476-470a-87f5-525f75d12bcf"
name = "Root"
dimension = "3d"
"#
    ))
    .unwrap();
    let duplicate = project_named_3d_node(&duplicate, "Root").unwrap_err();
    assert!(duplicate.contains("more than one node named `Root`"), "{duplicate}");

    let non_3d = parse_node_file(&format!(
        r#"
[node_file]
id = "3eab85aa-baf0-48e5-95ad-65d7f8816ed7"
name = "main"
format_version = {NODE_FORMAT}

[[node]]
id = "0c1ce500-786f-49e8-b572-728ac98b2c3f"
name = "Root"
dimension = "general"
"#
    ))
    .unwrap();
    let non_3d = project_named_3d_node(&non_3d, "Root").unwrap_err();
    assert!(non_3d.contains("dimension `general`"), "{non_3d}");
}

fn world_with_position(position_x: &str) -> acacia_node::NodeFile {
    parse_node_file(&format!(
        r#"
[node_file]
id = "3eab85aa-baf0-48e5-95ad-65d7f8816ed7"
name = "main"
format_version = {NODE_FORMAT}

[[node]]
id = "0c1ce500-786f-49e8-b572-728ac98b2c3f"
name = "Root"
dimension = "3d"

[node.transform_3d]
position = [{position_x}, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#
    ))
    .unwrap()
}
