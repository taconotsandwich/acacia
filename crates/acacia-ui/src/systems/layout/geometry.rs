use acacia_ui_layout::{DirtyFlags, LayoutResult};

use crate::mounted::MountedUiInstance;
use crate::systems::coordinates::{node_coordinates, ChildSpace};

#[derive(PartialEq)]
pub(super) struct Placement {
    border: [u32; 4],
    content: Option<[u32; 4]>,
    fragments: Vec<[u32; 4]>,
}

fn rect_key(rect: LayoutResult) -> [u32; 4] {
    [rect.x, rect.y, rect.width, rect.height].map(f32::to_bits)
}

pub(super) fn capture(state: &MountedUiInstance) -> Vec<Option<Placement>> {
    let mut placed: Vec<_> = (0..state.node_count()).map(|_| None).collect();
    let mut stack = vec![(state.root(), ChildSpace::root())];
    while let Some((node, space)) = stack.pop() {
        #[cfg(any(test, feature = "test-support"))]
        crate::test_support::record(crate::test_support::Work::Placement(node));
        let Some(coordinates) = node_coordinates(
            state.view(),
            &state.layout_tree,
            &state.inline_layout,
            node,
            space,
        ) else {
            continue;
        };
        let content = state.nodes[node as usize].taffy_node.map(|id| {
            let (x, y) = state.layout_tree.content_origin(id);
            let (width, height) = state.layout_tree.content_box(id);
            [x, y, width, height].map(f32::to_bits)
        });
        placed[node as usize] = Some(Placement {
            border: rect_key(coordinates.border_box),
            content,
            fragments: state
                .inline_layout
                .fragments(node)
                .iter()
                .copied()
                .map(rect_key)
                .collect(),
        });
        stack.extend(
            state
                .view()
                .children(node)
                .iter()
                .map(|&child| (child, coordinates.into())),
        );
    }
    placed
}

pub(super) fn invalidate_moved(state: &mut MountedUiInstance, previous: Vec<Option<Placement>>) {
    for (index, (old, new)) in previous.into_iter().zip(capture(state)).enumerate() {
        if old != new {
            state.geometry_cache.remove(index as u32);
            state.nodes[index].mark(DirtyFlags::PAINT_DIRTY);
        }
    }
}
