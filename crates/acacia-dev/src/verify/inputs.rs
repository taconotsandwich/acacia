use std::path::Path;

use super::step::Step;

const WHOLE_TREE: &str = ".";

/// Repository source inputs for each step, positionally matching `steps`.
///
/// Cargo metadata describes package edges, not arbitrary workspace files read
/// by build scripts, proc macros, compile-time includes, or test targets.
/// Managed projects can likewise import files outside their own directory.
/// Every reusable pass therefore binds the complete Git-visible repository tree.
pub(crate) fn step_pathspecs(_root: &Path, steps: &[Step]) -> Vec<Vec<String>> {
    steps.iter().map(|_| vec![WHOLE_TREE.to_string()]).collect()
}
