use alloc::collections::{BTreeMap, BTreeSet};

use uuid::Uuid;

use crate::file::NodeFile;
use crate::load::parse_node_file;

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
    ours: acacia_binary::Value,
    theirs: acacia_binary::Value,
}

/// A conflict record for an entire node (deleted vs modified).
#[derive(Debug)]
struct NodeConflict {
    /// The node table from the side that kept it.
    kept: acacia_binary::Table,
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
    let base_file: NodeFile = match parse_node_file(base) {
        Ok(f) => f,
        Err(_) => return MergeResult::Conflict(ours.to_string()),
    };
    let ours_file: NodeFile = match parse_node_file(ours) {
        Ok(f) => f,
        Err(_) => return MergeResult::Conflict(ours.to_string()),
    };
    let theirs_file: NodeFile = match parse_node_file(theirs) {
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
        Clean(acacia_binary::Table),
        PropertyConflicts {
            merged_clean: acacia_binary::Table,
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
                let base_empty = acacia_binary::Table::new();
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
        let mut result_table = acacia_binary::Table::new();
        result_table.insert(
            "node_file".to_string(),
            acacia_binary::Value::Table(merged_header),
        );

        let nodes_array: Vec<acacia_binary::Value> = merged_nodes
            .into_iter()
            .map(|n| match n {
                MergedNode::Clean(t) => acacia_binary::Value::Table(t),
                _ => unreachable!(),
            })
            .collect();
        result_table.insert("node".to_string(), acacia_binary::Value::Array(nodes_array));

        let result_str = toml::to_string_pretty(&result_table).unwrap_or_else(|_| ours.to_string());
        return MergeResult::Clean(result_str);
    }

    // Build output with git conflict markers.
    let mut output = String::new();

    // Write header as clean TOML.
    let mut header_table = acacia_binary::Table::new();
    header_table.insert(
        "node_file".to_string(),
        acacia_binary::Value::Table(merged_header),
    );
    if let Ok(header_str) = toml::to_string_pretty(&header_table) {
        output.push_str(&header_str);
    }

    // Write each node, inserting conflict markers where needed.
    for node in merged_nodes {
        output.push('\n');
        match node {
            MergedNode::Clean(table) => {
                let mut wrapper = acacia_binary::Table::new();
                wrapper.insert(
                    "node".to_string(),
                    acacia_binary::Value::Array(vec![acacia_binary::Value::Table(table)]),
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
                let mut wrapper = acacia_binary::Table::new();
                wrapper.insert(
                    "node".to_string(),
                    acacia_binary::Value::Array(vec![acacia_binary::Value::Table(merged_clean)]),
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
                    let mut wrapper = acacia_binary::Table::new();
                    wrapper.insert(
                        "node".to_string(),
                        acacia_binary::Value::Array(vec![acacia_binary::Value::Table(
                            conflict.kept.clone(),
                        )]),
                    );
                    if let Ok(s) = toml::to_string_pretty(&wrapper) {
                        output.push_str(&s);
                    }
                }
                // else: ours deleted, nothing to show on ours side.
                output.push_str("=======\n");
                if conflict.description.contains("modified in theirs") {
                    // Theirs has the node, ours deleted it.
                    let mut wrapper = acacia_binary::Table::new();
                    wrapper.insert(
                        "node".to_string(),
                        acacia_binary::Value::Array(vec![acacia_binary::Value::Table(
                            conflict.kept,
                        )]),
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

/// Format a value for inline display in conflict markers.
fn format_toml_value(value: &acacia_binary::Value) -> String {
    match value {
        acacia_binary::Value::String(s) => {
            let escaped = s
                .replace('\\', "\\\\")
                .replace('"', "\\\"")
                .replace('\n', "\\n")
                .replace('\r', "\\r")
                .replace('\t', "\\t");
            format!("\"{}\"", escaped)
        }
        acacia_binary::Value::Integer(i) => i.to_string(),
        acacia_binary::Value::Float(f) => {
            let s = f.to_string();
            if s.contains('.') {
                s
            } else {
                format!("{s}.0")
            }
        }
        acacia_binary::Value::Boolean(b) => b.to_string(),
        other => toml::to_string(other).unwrap_or_else(|_| format!("{:?}", other)),
    }
}

/// Convert a NodeFile's nodes into a UUID -> raw value table map.
///
/// NOTE: The lookup key `"node"` must match the serde rename on
/// `NodeFile::nodes` (`#[serde(rename = "node")]` in `file.rs`).
/// If that attribute ever changes, this key must be updated to match.
fn nodes_by_uuid(tree: &NodeFile) -> BTreeMap<Uuid, acacia_binary::Table> {
    let toml_str = toml::to_string_pretty(tree).unwrap_or_default();
    let raw: acacia_binary::Value = toml::from_str(&toml_str)
        .unwrap_or(acacia_binary::Value::Table(acacia_binary::Table::new()));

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
) -> acacia_binary::Table {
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

fn header_to_table(header: &crate::file::NodeHeader) -> acacia_binary::Table {
    let value = acacia_binary::to_value(header)
        .unwrap_or(acacia_binary::Value::Table(acacia_binary::Table::new()));
    match value {
        acacia_binary::Value::Table(t) => t,
        _ => acacia_binary::Table::new(),
    }
}

/// Merge a single node's properties field-by-field.
/// Returns (merged_table_without_conflicts, list_of_conflicts).
/// The merged table contains only the cleanly resolved values; conflicting keys
/// retain the ours value in the table (for context) and the conflict details
/// are returned separately for git-marker rendering.
fn merge_node(
    base: &acacia_binary::Table,
    ours: &acacia_binary::Table,
    theirs: &acacia_binary::Table,
) -> (acacia_binary::Table, Vec<PropertyConflict>) {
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
                    ours: acacia_binary::Value::String("<deleted>".to_string()),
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
#[path = "tests/merge/mod.rs"]
mod tests;
