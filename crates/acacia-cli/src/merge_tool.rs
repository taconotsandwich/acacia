use std::path::Path;

use acacia_node::{MergeResult, three_way_merge};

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
#[path = "tests/merge_tool/mod.rs"]
mod tests;
