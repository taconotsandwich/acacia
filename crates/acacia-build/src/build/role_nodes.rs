use acacia_import::AuthoringComponents;
use acacia_node::NodeFile;

use super::BuildContext;

/// Leaves out of `node_file` the nodes and components that do not belong in
/// this build's role, with the components of packages outside its runtime
/// set, and returns their names, or an issue for each node whose role is
/// wrong ([`AuthoringComponents::filter_for_role`]).
pub(super) fn filter_nodes_for_role(
    ctx: &BuildContext,
    components: &AuthoringComponents,
    node_file: &mut NodeFile,
) -> Result<Vec<String>, Vec<String>> {
    components.filter_for_role(node_file, ctx.role, |package| ctx.runtime_includes(package))
}
