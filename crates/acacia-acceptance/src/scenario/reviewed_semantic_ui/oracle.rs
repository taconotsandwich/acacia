use acacia_core::Rect;
use glam::Vec2;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::scenario) struct SemanticNode<'a> {
    pub(in crate::scenario) id: &'a str,
    pub(in crate::scenario) rect: Rect,
    pub(in crate::scenario) z_index: i32,
    pub(in crate::scenario) enabled: bool,
    pub(in crate::scenario) focusable: bool,
    pub(in crate::scenario) ancestor_clip: Option<Rect>,
}

pub(in crate::scenario) fn physical_recipient<'a>(nodes: &'a [SemanticNode<'a>], point: [f32; 2]) -> Option<&'a str> {
    let point = Vec2::from_array(point);
    nodes
        .iter()
        .enumerate()
        .filter(|(_, node)| node.rect.contains(point) && node.ancestor_clip.is_none_or(|clip| clip.contains(point)))
        .max_by_key(|(source_order, node)| (node.z_index, *source_order))
        .map(|(_, node)| node.id)
}

pub(in crate::scenario) fn activation_recipient<'a>(nodes: &'a [SemanticNode<'a>], point: [f32; 2]) -> Option<&'a str> {
    let physical = physical_recipient(nodes, point)?;
    nodes
        .iter()
        .find(|node| node.id == physical && node.enabled)
        .map(|node| node.id)
}

pub(in crate::scenario) fn focus_recipient<'a>(nodes: &'a [SemanticNode<'a>], point: [f32; 2]) -> Option<&'a str> {
    let activated = activation_recipient(nodes, point)?;
    nodes
        .iter()
        .find(|node| node.id == activated && node.focusable)
        .map(|node| node.id)
}

#[cfg(test)]
#[path = "../../tests/scenario/reviewed_semantic_ui/oracle/mod.rs"]
mod tests;
