use std::collections::{BTreeMap, BTreeSet};

use uuid::Uuid;

use crate::file::NodeFile;

/// Result of a three-way merge.
#[derive(Debug, Clone, PartialEq)]
pub enum MergeResult {
    /// Clean merge with the resulting TOML string.
    Clean(String),
    /// Merge with conflicts; the string contains git-standard conflict markers.
    /// The output is intentionally invalid TOML so git merge tools can process it.
    Conflict(String),
}

/// A conflict record for a single node property.
#[derive(Debug)]
struct PropertyConflict {
    key: String,
    ours: toml::Value,
    theirs: toml::Value,
}

/// A conflict record for an entire node (deleted vs modified).
#[derive(Debug)]
struct NodeConflict {
    /// The node table from the side that kept it.
    kept: toml::Table,
    /// Description of the conflict.
    description: String,
}

/// Perform a three-way merge of `.acacia` TOML files.
///
/// `base` is the common ancestor, `ours` and `theirs` are the two divergent versions.
///
/// When conflicts occur, the output contains standard git conflict markers
/// (`<<<<<<< ours` / `=======` / `>>>>>>> theirs`) and is intentionally
/// invalid TOML so that git-based merge tools can process the file.
pub fn three_way_merge(base: &str, ours: &str, theirs: &str) -> MergeResult {
    let base_file: NodeFile = match toml::from_str(base) {
        Ok(f) => f,
        Err(_) => return MergeResult::Conflict(ours.to_string()),
    };
    let ours_file: NodeFile = match toml::from_str(ours) {
        Ok(f) => f,
        Err(_) => return MergeResult::Conflict(ours.to_string()),
    };
    let theirs_file: NodeFile = match toml::from_str(theirs) {
        Ok(f) => f,
        Err(_) => return MergeResult::Conflict(ours.to_string()),
    };

    let base_nodes = nodes_by_uuid(&base_file);
    let ours_nodes = nodes_by_uuid(&ours_file);
    let theirs_nodes = nodes_by_uuid(&theirs_file);

    let all_uuids: BTreeSet<Uuid> = base_nodes
        .keys()
        .chain(ours_nodes.keys())
        .chain(theirs_nodes.keys())
        .copied()
        .collect();

    // Each entry is either a cleanly merged node table, or a conflict needing markers.
    enum MergedNode {
        Clean(toml::Table),
        PropertyConflicts {
            merged_clean: toml::Table,
            conflicts: Vec<PropertyConflict>,
        },
        NodeConflict(NodeConflict),
    }

    let mut merged_nodes: Vec<MergedNode> = Vec::new();
    let mut has_conflict = false;

    // Merge node file header field-by-field.
    let merged_header = merge_header(&base_file.header, &ours_file.header, &theirs_file.header);

    for uuid in &all_uuids {
        let in_base = base_nodes.get(uuid);
        let in_ours = ours_nodes.get(uuid);
        let in_theirs = theirs_nodes.get(uuid);

        match (in_base, in_ours, in_theirs) {
            // Node exists in all three: merge properties.
            (Some(base_node), Some(ours_node), Some(theirs_node)) => {
                let (merged, conflicts) = merge_node(base_node, ours_node, theirs_node);
                if conflicts.is_empty() {
                    merged_nodes.push(MergedNode::Clean(merged));
                } else {
                    has_conflict = true;
                    merged_nodes.push(MergedNode::PropertyConflicts {
                        merged_clean: merged,
                        conflicts,
                    });
                }
            }

            // Added in ours only.
            (None, Some(ours_node), None) => {
                merged_nodes.push(MergedNode::Clean((*ours_node).clone()));
            }

            // Added in theirs only.
            (None, None, Some(theirs_node)) => {
                merged_nodes.push(MergedNode::Clean((*theirs_node).clone()));
            }

            // Added in both (same UUID, both added).
            (None, Some(ours_node), Some(theirs_node)) => {
                let base_empty = toml::Table::new();
                let (merged, conflicts) = merge_node(&base_empty, ours_node, theirs_node);
                if conflicts.is_empty() {
                    merged_nodes.push(MergedNode::Clean(merged));
                } else {
                    has_conflict = true;
                    merged_nodes.push(MergedNode::PropertyConflicts {
                        merged_clean: merged,
                        conflicts,
                    });
                }
            }

            // Deleted in ours, unchanged or deleted in theirs.
            (Some(_), None, None) => {
                // Both deleted or ours deleted, theirs also deleted. Skip.
            }
            (Some(base_node), None, Some(theirs_node)) => {
                if *theirs_node == *base_node {
                    // Theirs unchanged, ours deleted -> accept deletion.
                } else {
                    // Deleted in ours, modified in theirs -> conflict.
                    has_conflict = true;
                    merged_nodes.push(MergedNode::NodeConflict(NodeConflict {
                        kept: (*theirs_node).clone(),
                        description: "deleted in ours, modified in theirs".to_string(),
                    }));
                }
            }
            (Some(base_node), Some(ours_node), None) => {
                if *ours_node == *base_node {
                    // Ours unchanged, theirs deleted -> accept deletion.
                } else {
                    // Modified in ours, deleted in theirs -> conflict.
                    has_conflict = true;
                    merged_nodes.push(MergedNode::NodeConflict(NodeConflict {
                        kept: (*ours_node).clone(),
                        description: "modified in ours, deleted in theirs".to_string(),
                    }));
                }
            }

            // Not in any version -- impossible given how we built all_uuids.
            (None, None, None) => unreachable!(),
        }
    }

    if !has_conflict {
        // Build clean TOML output.
        let mut result_table = toml::Table::new();
        result_table.insert("node_file".to_string(), toml::Value::Table(merged_header));

        let nodes_array: Vec<toml::Value> = merged_nodes
            .into_iter()
            .map(|n| match n {
                MergedNode::Clean(t) => toml::Value::Table(t),
                _ => unreachable!(),
            })
            .collect();
        result_table.insert("node".to_string(), toml::Value::Array(nodes_array));

        let result_str = toml::to_string_pretty(&result_table).unwrap_or_else(|_| ours.to_string());
        return MergeResult::Clean(result_str);
    }

    // Build output with git conflict markers.
    let mut output = String::new();

    // Write header as clean TOML.
    let mut header_table = toml::Table::new();
    header_table.insert("node_file".to_string(), toml::Value::Table(merged_header));
    if let Ok(header_str) = toml::to_string_pretty(&header_table) {
        output.push_str(&header_str);
    }

    // Write each node, inserting conflict markers where needed.
    for node in merged_nodes {
        output.push('\n');
        match node {
            MergedNode::Clean(table) => {
                let mut wrapper = toml::Table::new();
                wrapper.insert(
                    "node".to_string(),
                    toml::Value::Array(vec![toml::Value::Table(table)]),
                );
                if let Ok(s) = toml::to_string_pretty(&wrapper) {
                    output.push_str(&s);
                }
            }
            MergedNode::PropertyConflicts {
                merged_clean,
                conflicts,
            } => {
                // Write the non-conflicting parts of this node.
                let mut wrapper = toml::Table::new();
                wrapper.insert(
                    "node".to_string(),
                    toml::Value::Array(vec![toml::Value::Table(merged_clean)]),
                );
                if let Ok(s) = toml::to_string_pretty(&wrapper) {
                    output.push_str(&s);
                }
                // Append conflict markers for each conflicted property.
                for conflict in conflicts {
                    output.push_str("<<<<<<< ours\n");
                    output.push_str(&format!(
                        "{} = {}\n",
                        conflict.key,
                        format_toml_value(&conflict.ours)
                    ));
                    output.push_str("=======\n");
                    output.push_str(&format!(
                        "{} = {}\n",
                        conflict.key,
                        format_toml_value(&conflict.theirs)
                    ));
                    output.push_str(">>>>>>> theirs\n");
                }
            }
            MergedNode::NodeConflict(conflict) => {
                output.push_str("<<<<<<< ours\n");
                if conflict.description.contains("modified in ours") {
                    // Ours has the node, theirs deleted it.
                    let mut wrapper = toml::Table::new();
                    wrapper.insert(
                        "node".to_string(),
                        toml::Value::Array(vec![toml::Value::Table(conflict.kept.clone())]),
                    );
                    if let Ok(s) = toml::to_string_pretty(&wrapper) {
                        output.push_str(&s);
                    }
                }
                // else: ours deleted, nothing to show on ours side.
                output.push_str("=======\n");
                if conflict.description.contains("modified in theirs") {
                    // Theirs has the node, ours deleted it.
                    let mut wrapper = toml::Table::new();
                    wrapper.insert(
                        "node".to_string(),
                        toml::Value::Array(vec![toml::Value::Table(conflict.kept)]),
                    );
                    if let Ok(s) = toml::to_string_pretty(&wrapper) {
                        output.push_str(&s);
                    }
                }
                // else: theirs deleted, nothing to show on theirs side.
                output.push_str(">>>>>>> theirs\n");
            }
        }
    }

    MergeResult::Conflict(output)
}

/// Format a TOML value for inline display in conflict markers.
fn format_toml_value(value: &toml::Value) -> String {
    match value {
        toml::Value::String(s) => {
            let escaped = s
                .replace('\\', "\\\\")
                .replace('"', "\\\"")
                .replace('\n', "\\n")
                .replace('\r', "\\r")
                .replace('\t', "\\t");
            format!("\"{}\"", escaped)
        }
        toml::Value::Integer(i) => i.to_string(),
        toml::Value::Float(f) => {
            let s = f.to_string();
            if s.contains('.') {
                s
            } else {
                format!("{s}.0")
            }
        }
        toml::Value::Boolean(b) => b.to_string(),
        other => toml::to_string(other).unwrap_or_else(|_| format!("{:?}", other)),
    }
}

/// Convert a NodeFile's nodes into a UUID -> raw TOML table map.
///
/// NOTE: The lookup key `"node"` must match the serde rename on
/// `NodeFile::nodes` (`#[serde(rename = "node")]` in `file.rs`).
/// If that attribute ever changes, this key must be updated to match.
fn nodes_by_uuid(tree: &NodeFile) -> BTreeMap<Uuid, toml::Table> {
    let toml_str = toml::to_string_pretty(tree).unwrap_or_default();
    let raw: toml::Value =
        toml::from_str(&toml_str).unwrap_or(toml::Value::Table(toml::Table::new()));

    let mut map = BTreeMap::new();

    // Key "node" corresponds to `#[serde(rename = "node")]` on NodeFile::nodes.
    if let Some(nodes) = raw.get("node").and_then(|v| v.as_array()) {
        for node_value in nodes {
            if let Some(table) = node_value.as_table() {
                if let Some(id_str) = table.get("id").and_then(|v| v.as_str()) {
                    if let Ok(uuid) = id_str.parse::<Uuid>() {
                        map.insert(uuid, table.clone());
                    }
                }
            }
        }
    }

    map
}

/// Merge the node file header field-by-field.
fn merge_header(
    base: &crate::file::NodeHeader,
    ours: &crate::file::NodeHeader,
    theirs: &crate::file::NodeHeader,
) -> toml::Table {
    let base_table = header_to_table(base);
    let ours_table = header_to_table(ours);
    let theirs_table = header_to_table(theirs);

    let mut merged = ours_table.clone();

    for (key, theirs_val) in &theirs_table {
        let base_val = base_table.get(key);
        let ours_val = ours_table.get(key);

        match (base_val, ours_val) {
            (Some(bv), Some(ov)) if ov == bv && theirs_val != bv => {
                // Ours unchanged, theirs changed -> take theirs.
                merged.insert(key.clone(), theirs_val.clone());
            }
            (Some(_), Some(_)) => {
                // If both changed to different values, keep ours (header conflicts are rare).
            }
            (None, None) => {
                // New in theirs.
                merged.insert(key.clone(), theirs_val.clone());
            }
            _ => {}
        }
    }

    merged
}

fn header_to_table(header: &crate::file::NodeHeader) -> toml::Table {
    let value = toml::Value::try_from(header).unwrap_or(toml::Value::Table(toml::Table::new()));
    match value {
        toml::Value::Table(t) => t,
        _ => toml::Table::new(),
    }
}

/// Merge a single node's properties field-by-field.
/// Returns (merged_table_without_conflicts, list_of_conflicts).
/// The merged table contains only the cleanly resolved values; conflicting keys
/// retain the ours value in the table (for context) and the conflict details
/// are returned separately for git-marker rendering.
fn merge_node(
    base: &toml::Table,
    ours: &toml::Table,
    theirs: &toml::Table,
) -> (toml::Table, Vec<PropertyConflict>) {
    let mut merged = ours.clone();
    let mut conflicts = Vec::new();

    let all_keys: BTreeSet<&String> = base
        .keys()
        .chain(ours.keys())
        .chain(theirs.keys())
        .collect();

    for key in &all_keys {
        let key: &str = key;
        let base_val = base.get(key);
        let ours_val = ours.get(key);
        let theirs_val = theirs.get(key);

        match (base_val, ours_val, theirs_val) {
            // Both changed from base.
            (Some(bv), Some(ov), Some(tv)) => {
                if ov != bv && tv != bv && ov != tv {
                    // Same property, different values -> conflict.
                    conflicts.push(PropertyConflict {
                        key: key.to_string(),
                        ours: ov.clone(),
                        theirs: tv.clone(),
                    });
                } else if ov == bv && tv != bv {
                    // Only theirs changed.
                    merged.insert(key.to_string(), tv.clone());
                }
                // If only ours changed, or both changed to same value, keep ours (already in merged).
            }

            // Added in theirs only.
            (None, None, Some(tv)) => {
                merged.insert(key.to_string(), tv.clone());
            }

            // Removed in theirs, still in ours.
            (Some(bv), Some(ov), None) if ov == bv => {
                // Ours unchanged, theirs removed -> remove.
                merged.remove(key);
            }

            (Some(_), Some(_), None) => {
                // If ours modified and theirs removed, keep ours (conflict-like but we favor keeping).
            }

            // Removed in ours, still in theirs.
            (Some(bv), None, Some(tv)) if tv != bv => {
                // Theirs modified, ours removed -> conflict.
                conflicts.push(PropertyConflict {
                    key: key.to_string(),
                    ours: toml::Value::String("<deleted>".to_string()),
                    theirs: tv.clone(),
                });
                merged.insert(key.to_string(), tv.clone());
            }

            (Some(_), None, Some(_)) => {
                // If theirs unchanged, ours removed -> keep removed.
            }

            _ => {}
        }
    }

    (merged, conflicts)
}

#[cfg(test)]
mod tests {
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
            s.push_str(&format!(
                r#"
[[node]]
id = "{}"
name = "{}"
order = 0

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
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
                let parsed: Result<toml::Value, _> = toml::from_str(&s);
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
}
