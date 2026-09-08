//! The one place an image's box inside its element is decided.
//!
//! Three kinds of image reach the same pipeline: a replaced element's own
//! pixels, a CSS background image, and the surface a package hands paint every
//! frame. Before this module they were fitted by two different code paths and
//! only one of them could letterbox, which is why an attached video stretched.
//! Everything here answers the same two questions for all three -- how big the
//! image is inside the quad, and where in the quad that box sits -- so a
//! background image and a replaced image can never disagree about what
//! `cover` means.
//!
//! Nothing here reaches the GPU. Fitting lands on the tile fields the image
//! shader already reads (`tile_origin`, `tile_size`, `repeat_mode`), so a box
//! that is smaller than its quad is simply a tile the shader does not repeat
//! and the quad clips whatever runs past it. No new instance field, no new
//! shader, and a fitting change costs a draw-list rebuild rather than an
//! upload.

use crate::instance::{
    UiBackgroundPositionAxis, UiImageGpuInstance, UiImageLength, UiObjectFit, UiObjectImageLayout,
};

impl UiObjectImageLayout {
    /// Map a quad coordinate into its fitted image, using the same sizing and
    /// positioning rules as ordinary image instances. Coordinates outside the
    /// unit square are uncovered parts of the element.
    pub fn sample_transform(self, natural: [f32; 2], area: [f32; 2]) -> [f32; 6] {
        let identity = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
        if !has_proportions(natural) || !has_proportions(area) {
            return identity;
        }
        let size = fit_size(self.fit, area, natural);
        if !has_proportions(size) {
            return identity;
        }
        let origin = place(self.position, area, size);
        [
            area[0] / size[0],
            0.0,
            0.0,
            area[1] / size[1],
            -origin[0] / size[0],
            -origin[1] / size[1],
        ]
    }
}

/// The size an image of `natural` pixels occupies inside `area` under `fit`.
///
/// A source whose natural size is not yet known -- an image still loading, a
/// dynamic surface that has produced no frame -- has no proportions to
/// preserve, so every fit falls back to the quad. That is exactly what the
/// engine drew before fitting existed, so an image's geometry never jumps
/// while it waits for pixels; it settles when they arrive.
pub(super) fn fit_size(fit: UiObjectFit, area: [f32; 2], natural: [f32; 2]) -> [f32; 2] {
    if fit == UiObjectFit::Fill || !has_proportions(natural) {
        return area;
    }
    match fit {
        UiObjectFit::Fill => area,
        UiObjectFit::None => natural,
        UiObjectFit::Contain => scaled(natural, contain_scale(area, natural)),
        UiObjectFit::Cover => {
            let scale = (area[0] / natural[0]).max(area[1] / natural[1]);
            scaled(natural, scale)
        }
        // The smaller of `none` and `contain`: shrink as far as fitting asks,
        // never enlarge.
        UiObjectFit::ScaleDown => scaled(natural, contain_scale(area, natural).min(1.0)),
    }
}

/// Whether a natural size states real proportions.
pub(super) fn has_proportions(natural: [f32; 2]) -> bool {
    natural[0] > 0.0 && natural[1] > 0.0 && natural[0].is_finite() && natural[1].is_finite()
}

fn contain_scale(area: [f32; 2], natural: [f32; 2]) -> f32 {
    (area[0] / natural[0]).min(area[1] / natural[1])
}

fn scaled(natural: [f32; 2], scale: f32) -> [f32; 2] {
    [natural[0] * scale, natural[1] * scale]
}

/// Where a box of `size` sits inside `area`, per axis.
pub(super) fn place(
    position: [UiBackgroundPositionAxis; 2],
    area: [f32; 2],
    size: [f32; 2],
) -> [f32; 2] {
    [
        place_axis(position[0], area[0], size[0]),
        place_axis(position[1], area[1], size[1]),
    ]
}

/// Where one axis of a box of `tile` sits inside `area`.
///
/// `Offset`'s percentage follows the CSS rule and is a fraction of the space
/// the box leaves over, which is what makes `50%` centre and `100%` sit flush
/// against the far edge whatever the box's size. An edge offset is measured
/// from the edge it names, against the whole area.
pub(super) fn place_axis(position: UiBackgroundPositionAxis, area: f32, tile: f32) -> f32 {
    match position {
        UiBackgroundPositionAxis::Offset(UiImageLength::Px(value)) => value,
        UiBackgroundPositionAxis::Offset(UiImageLength::Percent(value)) => {
            (area - tile) * value / 100.0
        }
        UiBackgroundPositionAxis::Start(value) => resolve_image_length(value, area),
        UiBackgroundPositionAxis::End(value) => area - tile - resolve_image_length(value, area),
    }
}

pub(super) fn resolve_image_length(value: UiImageLength, basis: f32) -> f32 {
    match value {
        UiImageLength::Px(value) => value,
        UiImageLength::Percent(value) => basis * value / 100.0,
    }
}

/// Resolve a replaced element's image onto the tile fields.
///
/// Replaced content never repeats and never spaces, so the shader is given one
/// tile and told not to tile it: anything the fit puts outside the quad is
/// clipped, and anything it leaves uncovered stays uncovered.
pub(super) fn resolve_object_image_layout(
    instance: &mut UiImageGpuInstance,
    layout: UiObjectImageLayout,
    natural_size: [f32; 2],
) {
    let area = instance.size;
    let tile = fit_size(layout.fit, area, natural_size);
    instance.tile_origin = place(layout.position, area, tile);
    instance.tile_size = tile;
    instance.tile_spacing = [0.0, 0.0];
    instance.repeat_mode = [0, 0];
}
