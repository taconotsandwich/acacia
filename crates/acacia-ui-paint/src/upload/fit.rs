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
    /// Used position in logical pixels inside the image quad. Unknown natural
    /// sizes follow the same fill fallback as painting.
    pub fn position_offset(self, natural: [f32; 2], area: [f32; 2]) -> [f32; 2] {
        place(self.position, area, fit_size(self.fit, area, natural))
    }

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

/// Narrow an authored quad onto the picture a planar source's transform puts
/// in it.
///
/// A planar frame's owner fits it itself, folding the fit into the transform
/// from quad coordinate to plane coordinate, and the shader drops whatever
/// lands outside the plane. The picture's box is therefore where that
/// transform reaches the plane's edges. Stating it on the tile fields, with
/// the UVs spanning the same quad coordinates, draws the same picture and
/// gives [`snap_to_pixels`] a box to round, so a letterboxed video lands on
/// whole pixels like a letterboxed image. A plane turned other than by
/// quarter turns has no box along the quad's axes and leaves the quad as it
/// was.
pub(super) fn resolve_sampled_picture(instance: &mut UiImageGpuInstance, transform: [f32; 6]) {
    let [m0, m1, m2, m3, m4, m5] = transform;
    // The scale and offset of the plane axis each quad axis drives.
    let axes = if m1 == 0.0 && m2 == 0.0 {
        [(m0, m4), (m3, m5)]
    } else if m0 == 0.0 && m3 == 0.0 {
        [(m1, m5), (m2, m4)]
    } else {
        return;
    };
    for (axis, (scale, offset)) in axes.into_iter().enumerate() {
        let span = instance.uv_max[axis] - instance.uv_min[axis];
        if scale == 0.0 || span <= 0.0 {
            continue;
        }
        let near = -offset / scale;
        let far = (1.0 - offset) / scale;
        let (low, high) = (near.min(far), near.max(far));
        let local = |uv: f32| {
            instance.tile_origin[axis]
                + instance.tile_size[axis] * (uv - instance.uv_min[axis]) / span
        };
        let (start, end) = (local(low), local(high));
        instance.tile_origin[axis] = start;
        instance.tile_size[axis] = end - start;
        instance.uv_min[axis] = low;
        instance.uv_max[axis] = high;
    }
}

/// Round a fitted image's box onto whole pixels of the attachment it is
/// drawn into, on each axis it does not repeat along.
///
/// The shader keeps a pixel by where its centre falls against the box, and
/// the two triangles of a quad each interpolate that centre for themselves.
/// An edge exactly on a centre -- a 100 px image centred in 101 px -- is kept
/// by one triangle and dropped by the other, so the edge comes out ragged. On
/// whole pixels no edge is on a centre. Those are the attachment's, not the
/// layout's: at a scale factor of 1.25 a whole layout pixel can still end on
/// a centre. `to_pixels` maps the instance onto them, through the batch's
/// transform and then the grid of the window, rectangle or layer surface the
/// batch lands in. A turn or a skew crosses the pixels at an angle, leaving
/// no whole pixel to land on, so a box under one stays where the fit put it,
/// and so does a box tilted out of the plane, which has no `to_pixels` at all.
pub(super) fn snap_to_pixels(instance: &mut UiImageGpuInstance, to_pixels: Option<[f32; 6]>) {
    let Some([a, b, c, d, tx, ty]) = to_pixels else {
        return;
    };
    if b != 0.0 || c != 0.0 {
        return;
    }
    for (axis, scale, offset) in [(0, a, tx), (1, d, ty)] {
        if instance.repeat_mode[axis] != 0 || scale == 0.0 || !scale.is_finite() {
            continue;
        }
        // Halves round up on both edges, so a box keeps its width wherever
        // it starts.
        let whole = |local: f32| ((local * scale + offset + 0.5).floor() - offset) / scale;
        let start = instance.position[axis] + instance.tile_origin[axis];
        let near = whole(start);
        let far = whole(start + instance.tile_size[axis]);
        instance.tile_origin[axis] = near - instance.position[axis];
        instance.tile_size[axis] = far - near;
    }
}
