/// A single axis-aligned UI rectangle.
///
/// The shader renders this two ways from one instance:
/// - **fill** when `border_widths` are all zero: a rounded-rect fill clipped to
///   `corner_radii` (`[top_left, top_right, bottom_right, bottom_left]`);
/// - **border ring** when any `border_width` is non-zero: the annulus between
///   the outer rounded rect (`corner_radii`) and an inner rounded rect inset by
///   `border_widths` (`[top, right, bottom, left]`), leaving the interior
///   untouched so a transparent-background element keeps its transparent centre.
///
/// A plain square fill is simply all-zero `corner_radii` and `border_widths`.
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct UiRectInstance {
    pub position: [f32; 2],
    pub size: [f32; 2],
    pub color: [f32; 4],
    /// Outer corner radii: `[top_left, top_right, bottom_right, bottom_left]`.
    pub corner_radii: [f32; 4],
    /// Per-side border widths `[top, right, bottom, left]`. All zero => solid
    /// fill; any non-zero => border ring.
    pub border_widths: [f32; 4],
}

impl UiRectInstance {
    /// A square, un-rounded solid fill.
    pub fn solid(position: [f32; 2], size: [f32; 2], color: [f32; 4]) -> Self {
        Self {
            position,
            size,
            color,
            corner_radii: [0.0; 4],
            border_widths: [0.0; 4],
        }
    }

    /// A rounded solid fill with per-corner radii
    /// (`[top_left, top_right, bottom_right, bottom_left]`).
    pub fn fill(
        position: [f32; 2],
        size: [f32; 2],
        color: [f32; 4],
        corner_radii: [f32; 4],
    ) -> Self {
        Self {
            position,
            size,
            color,
            corner_radii,
            border_widths: [0.0; 4],
        }
    }

    /// A border ring: the stroke between the outer rounded rect and an inner
    /// rect inset by `border_widths` (`[top, right, bottom, left]`), with the
    /// interior left transparent.
    pub fn border_ring(
        position: [f32; 2],
        size: [f32; 2],
        color: [f32; 4],
        corner_radii: [f32; 4],
        border_widths: [f32; 4],
    ) -> Self {
        Self {
            position,
            size,
            color,
            corner_radii,
            border_widths,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct UiTextInstance {
    pub position: [f32; 2],
    pub size: [f32; 2],
    pub uv_min: [f32; 2],
    pub uv_max: [f32; 2],
    pub color: [f32; 4],
}

#[derive(Clone, Debug)]
pub struct UiImageInstance {
    pub key: String,
    pub instance: UiTextInstance,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct UiShadowInstance {
    pub position: [f32; 2],
    pub size: [f32; 2],
    pub color: [f32; 4],
    pub corner_radius: f32,
    pub blur_radius: f32,
    pub inset: f32, // 0.0 = outset, 1.0 = inset
    pub _padding: f32,
}

#[cfg(test)]
#[path = "tests/instance/mod.rs"]
mod tests;
