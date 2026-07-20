use std::path::Path;

use acacia_node::{three_way_merge, MergeResult};

use crate::error::CliError;

pub fn cmd_merge_tool(
    base: &Path,
    ours: &Path,
    theirs: &Path,
    _label: Option<&str>,
) -> Result<(), CliError> {
    let base_content = std::fs::read_to_string(base)?;
    let ours_content = std::fs::read_to_string(ours)?;
    let theirs_content = std::fs::read_to_string(theirs)?;

    match three_way_merge(&base_content, &ours_content, &theirs_content) {
        MergeResult::Clean(merged) => {
            std::fs::write(ours, merged)?;
            Ok(())
        }
        MergeResult::Conflict(merged) => {
            std::fs::write(ours, merged)?;
            Err(CliError::Other("merge conflict".to_string()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_tree(name: &str, node_name: &str, value: &str) -> String {
        format!(
            r#"[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "{name}"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "{node_name}"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.components.Speed]
value = {value}
"#
        )
    }

    #[test]
    fn clean_merge_writes_to_ours() {
        let dir = tempfile::tempdir().unwrap();
        let base_path = dir.path().join("base.acacia");
        let ours_path = dir.path().join("ours.acacia");
        let theirs_path = dir.path().join("theirs.acacia");

        let base = make_tree("Tree", "NodeA", "1.0");
        let ours = make_tree("Tree", "NodeA", "2.0");
        let theirs = make_tree("Tree", "NodeA", "1.0");

        std::fs::write(&base_path, &base).unwrap();
        std::fs::write(&ours_path, &ours).unwrap();
        std::fs::write(&theirs_path, &theirs).unwrap();

        let result = cmd_merge_tool(&base_path, &ours_path, &theirs_path, None);
        assert!(result.is_ok());

        let output = std::fs::read_to_string(&ours_path).unwrap();
        assert!(output.contains("2.0"));
    }

    #[test]
    fn conflict_returns_error_and_writes() {
        let dir = tempfile::tempdir().unwrap();
        let base_path = dir.path().join("base.acacia");
        let ours_path = dir.path().join("ours.acacia");
        let theirs_path = dir.path().join("theirs.acacia");

        let base = make_tree("Tree", "NodeA", "1.0");
        let ours = make_tree("Tree", "NodeA", "2.0");
        let theirs = make_tree("Tree", "NodeA", "3.0");

        std::fs::write(&base_path, &base).unwrap();
        std::fs::write(&ours_path, &ours).unwrap();
        std::fs::write(&theirs_path, &theirs).unwrap();

        let result = cmd_merge_tool(&base_path, &ours_path, &theirs_path, None);
        assert!(result.is_err());

        let output = std::fs::read_to_string(&ours_path).unwrap();
        assert!(!output.is_empty());
    }

    #[test]
    fn missing_file_returns_error() {
        let dir = tempfile::tempdir().unwrap();
        let result = cmd_merge_tool(
            &dir.path().join("missing.acacia"),
            &dir.path().join("ours.acacia"),
            &dir.path().join("theirs.acacia"),
            None,
        );
        assert!(result.is_err());
    }
}
