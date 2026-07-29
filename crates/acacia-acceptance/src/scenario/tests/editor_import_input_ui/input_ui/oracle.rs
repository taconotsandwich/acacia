#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Rect {
    pub(super) left: f32,
    pub(super) top: f32,
    pub(super) width: f32,
    pub(super) height: f32,
}

impl Rect {
    fn contains(self, [x, y]: [f32; 2]) -> bool {
        x >= self.left
            && x <= self.left + self.width
            && y >= self.top
            && y <= self.top + self.height
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct SemanticNode<'a> {
    pub(super) id: &'a str,
    pub(super) rect: Rect,
    pub(super) z_index: i32,
    pub(super) enabled: bool,
    pub(super) focusable: bool,
    pub(super) ancestor_clip: Option<Rect>,
}

pub(super) fn physical_recipient<'a>(
    nodes: &'a [SemanticNode<'a>],
    point: [f32; 2],
) -> Option<&'a str> {
    nodes
        .iter()
        .enumerate()
        .filter(|(_, node)| {
            node.rect.contains(point) && node.ancestor_clip.is_none_or(|clip| clip.contains(point))
        })
        .max_by_key(|(source_order, node)| (node.z_index, *source_order))
        .map(|(_, node)| node.id)
}

pub(super) fn activation_recipient<'a>(
    nodes: &'a [SemanticNode<'a>],
    point: [f32; 2],
) -> Option<&'a str> {
    let physical = physical_recipient(nodes, point)?;
    nodes
        .iter()
        .find(|node| node.id == physical && node.enabled)
        .map(|node| node.id)
}

pub(super) fn focus_recipient<'a>(
    nodes: &'a [SemanticNode<'a>],
    point: [f32; 2],
) -> Option<&'a str> {
    let activated = activation_recipient(nodes, point)?;
    nodes
        .iter()
        .find(|node| node.id == activated && node.focusable)
        .map(|node| node.id)
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: Rect = Rect {
        left: 0.0,
        top: 0.0,
        width: 20.0,
        height: 20.0,
    };

    #[test]
    fn independent_oracle_uses_z_index_before_source_order() {
        let nodes = [
            SemanticNode {
                id: "high",
                rect: BASE,
                z_index: 10,
                enabled: true,
                focusable: false,
                ancestor_clip: None,
            },
            SemanticNode {
                id: "later-low",
                rect: BASE,
                z_index: 0,
                enabled: true,
                focusable: false,
                ancestor_clip: None,
            },
        ];
        assert_eq!(physical_recipient(&nodes, [5.0, 5.0]), Some("high"));
    }

    #[test]
    fn independent_oracle_blocks_activation_on_disabled_recipient() {
        let nodes = [SemanticNode {
            id: "disabled",
            rect: BASE,
            z_index: 0,
            enabled: false,
            focusable: true,
            ancestor_clip: None,
        }];
        assert_eq!(physical_recipient(&nodes, [5.0, 5.0]), Some("disabled"));
        assert_eq!(activation_recipient(&nodes, [5.0, 5.0]), None);
        assert_eq!(focus_recipient(&nodes, [5.0, 5.0]), None);
    }

    #[test]
    fn independent_oracle_applies_ancestor_clip() {
        let nodes = [SemanticNode {
            id: "overflowing-child",
            rect: Rect {
                left: 10.0,
                top: 0.0,
                width: 20.0,
                height: 20.0,
            },
            z_index: 1,
            enabled: true,
            focusable: false,
            ancestor_clip: Some(BASE),
        }];
        assert_eq!(physical_recipient(&nodes, [25.0, 5.0]), None);
    }

    #[test]
    fn independent_oracle_focuses_only_focusable_recipient() {
        let nodes = [SemanticNode {
            id: "plain",
            rect: BASE,
            z_index: 0,
            enabled: true,
            focusable: false,
            ancestor_clip: None,
        }];
        assert_eq!(activation_recipient(&nodes, [5.0, 5.0]), Some("plain"));
        assert_eq!(focus_recipient(&nodes, [5.0, 5.0]), None);
    }
}
