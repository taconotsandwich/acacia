use crate::state::Node;
#[cfg(feature = "editor-package-acacia-ui")]
pub mod css_stylesheet;
#[cfg(feature = "editor-package-acacia-ui")]
pub mod ui_document;

pub fn selected_node_asset_row(
    nodes: &[Node],
    requested_asset_id: &str,
    asset_id: &str,
    requested_node_id: &str,
) -> String {
    if requested_asset_id == asset_id && nodes.iter().any(|node| node.id == requested_node_id) {
        return requested_node_id.to_string();
    }
    String::new()
}
