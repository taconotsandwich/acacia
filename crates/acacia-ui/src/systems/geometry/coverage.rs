//! `hit-test-alpha`: a pointer on an image element hits it only where the
//! image is at least that opaque.
//!
//! The alpha is the image's own, read from the mask the upload built beside
//! its natural size (see [`acacia_ui_paint::UiImageCoverage`]), at the texel
//! drawn under the pointer: the pointer is already in the box's own space,
//! past every transform above it, and from there it goes through the same
//! `object-fit` and `object-position` the image was drawn with. A pointer on
//! the part of the box the fit leaves uncovered is on no image at all.

use acacia_ui_paint::{UiCoverageMasks, UiImageCoverage, UiImagePlacement};

use crate::mounted::{MountedDom, MountedUiInstance};

/// The catalog image `idx` shows as its own content, when it shows one.
///
/// A package's attached surface outranks an authored `src`, as it does when
/// the element is drawn, and a surface with no catalog key has no mask.
fn content_image(tree: MountedDom<'_>, idx: u32) -> Option<&str> {
    match tree.image_source(idx) {
        Some(source) => source.asset_key(),
        None if tree.node(idx).tag == "img" => tree.value(idx, "src").filter(|key| !key.is_empty()),
        None => None,
    }
}

/// Ask for the mask of every image an element of `canvases` hit-tests with
/// alpha, and hand each canvas the masks there are.
///
/// Runs once a frame, before the upload, so a mask asked for this frame is
/// built from the texture the upload decodes this frame and hit-tested
/// against from the next.
pub(in crate::systems) fn share_coverage<'a>(
    canvases: impl Iterator<Item = &'a mut MountedUiInstance>,
    coverage: &mut UiImageCoverage,
) {
    coverage.begin_frame();
    for state in canvases {
        let tree = state.view();
        for idx in 0..state.nodes.len() as u32 {
            if tree.style(idx).hit_test_alpha > 0.0
                && let Some(key) = content_image(tree, idx)
            {
                coverage.want(key);
            }
        }
        state.image_coverage = coverage.masks();
    }
}

/// Whether the image `idx` shows is opaque enough at `point`, in the space
/// its border box `[x, y, width, height]` is measured in, for the pointer to
/// hit it there.
///
/// An element that asks for no alpha test, shows no catalog image, or whose
/// image has no mask yet is hit by its box, as it always was.
pub(crate) fn is_opaque_at(
    tree: MountedDom<'_>,
    masks: &UiCoverageMasks,
    idx: u32,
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
        Some(UiImagePlacement::Object(layout)) => layout,
        Some(UiImagePlacement::Background(_) | UiImagePlacement::Authored) => return true,
    };
    if width <= 0.0 || height <= 0.0 {
        return false;
    }
    let quad = [(point[0] - x) / width, (point[1] - y) / height];
    let [a, b, c, d, tx, ty] = layout.sample_transform(mask.natural_size(), [width, height]);
    let uv = [
        a * quad[0] + c * quad[1] + tx,
        b * quad[0] + d * quad[1] + ty,
    ];
    mask.alpha_at(uv) >= threshold.min(1.0)
}
