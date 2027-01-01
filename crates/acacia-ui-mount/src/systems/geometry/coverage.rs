//! `hit-test-alpha`: a pointer on an image element hits it only where the
//! image is at least that opaque.

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_layout::LayoutTree;
use acacia_ui_paint::{UICoverageMask, UICoverageMasks, UIImageCoverage, UIImagePlacement};

use super::boxes::{containing_block_width, content_paint_box};
use crate::ecs_dom::{UITreeView, UIWorldViews};
use crate::mounted::MountedUIInstance;

fn content_image<'a>(tree: UITreeView<'a, '_>, idx: Entity) -> Option<&'a str> {
    match tree.image_source(idx) {
        Some(source) => source.asset_key(),
        None if tree.tag(idx) == "img" => tree.value(idx, "src").filter(|key| !key.is_empty()),
        None => None,
    }
}

pub fn share_coverage<'a>(
    world: &World,
    canvases: impl Iterator<Item = &'a mut MountedUIInstance>,
    coverage: &mut UIImageCoverage,
) {
    coverage.begin_frame();
    let views = UIWorldViews::new(world);
    for state in canvases {
        let masks = coverage.masks();
        let mut changed = false;
        let tree = views.tree(state);
        for idx in tree.pre_order() {
            if tree.style(idx).hit_test_alpha > 0.0
                && let Some(key) = content_image(tree, idx)
            {
                coverage.want(key);
                changed |= !same_mask(state.image_coverage.get(key), masks.get(key));
            }
        }
        state.image_coverage = masks;
        // A mask built or dropped changes where its image is hit, and marks
        // no element.
        if changed {
            state
                .landings
                .get_mut()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .forget();
        }
    }
}

/// Whether an image has the mask it had: the same one, or none as before.
fn same_mask(had: Option<&UICoverageMask>, has: Option<&UICoverageMask>) -> bool {
    match (had, has) {
        (Some(had), Some(has)) => std::ptr::eq(had, has),
        (None, None) => true,
        _ => false,
    }
}

pub(crate) fn is_opaque_at(
    tree: UITreeView<'_, '_>,
    layout_tree: &LayoutTree,
    masks: &UICoverageMasks,
    idx: Entity,
    [x, y, width, height]: [f32; 4],
    point: [f32; 2],
) -> bool {
    let style = tree.style(idx);
    let threshold = style.hit_test_alpha;
    if threshold <= 0.0 {
        return true;
    }
    let Some(mask) = content_image(tree, idx).and_then(|key| masks.get(key)) else {
        return true;
    };
    let layout = match tree.image_placement(idx) {
        None => super::image_values::ui_object_image_layout(style),
        Some(UIImagePlacement::Object(layout)) => layout,
        Some(UIImagePlacement::Background(_) | UIImagePlacement::Authored) => return true,
    };
    let border_rect = acacia_core::engine::rect(x, y, width, height);
    let cb_width = containing_block_width(tree, layout_tree, idx, width);
    let content = content_paint_box(style, &border_rect, cb_width).rect;
    if content.width() <= 0.0 || content.height() <= 0.0 {
        return false;
    }
    let quad = [
        (point[0] - content.x()) / content.width(),
        (point[1] - content.y()) / content.height(),
    ];
    if !(0.0..=1.0).contains(&quad[0]) || !(0.0..=1.0).contains(&quad[1]) {
        return false;
    }
    let [a, b, c, d, tx, ty] = layout.sample_transform(mask.natural_size(), [content.width(), content.height()]);
    let uv = [a * quad[0] + c * quad[1] + tx, b * quad[0] + d * quad[1] + ty];
    mask.alpha_at(uv) >= threshold.min(1.0)
}
