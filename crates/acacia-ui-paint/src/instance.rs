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
mod tests {
    use super::*;
    use bytemuck::Zeroable;

    #[test]
    fn rect_instance_size() {
        // position(8) + size(8) + color(16) + corner_radii(16) + border_widths(16)
        assert_eq!(std::mem::size_of::<UiRectInstance>(), 64);
    }

    #[test]
    fn text_instance_size() {
        assert_eq!(std::mem::size_of::<UiTextInstance>(), 48);
    }

    #[test]
    fn rect_instance_zeroed() {
        let inst = UiRectInstance::zeroed();
        assert_eq!(inst.position, [0.0, 0.0]);
        assert_eq!(inst.size, [0.0, 0.0]);
        assert_eq!(inst.color, [0.0, 0.0, 0.0, 0.0]);
        assert_eq!(inst.corner_radii, [0.0; 4]);
        assert_eq!(inst.border_widths, [0.0; 4]);
    }

    #[test]
    fn rect_instance_constructors() {
        let solid = UiRectInstance::solid([1.0, 2.0], [3.0, 4.0], [1.0; 4]);
        assert_eq!(solid.corner_radii, [0.0; 4]);
        assert_eq!(solid.border_widths, [0.0; 4]);

        let fill = UiRectInstance::fill([1.0, 2.0], [3.0, 4.0], [1.0; 4], [5.0, 6.0, 7.0, 8.0]);
        assert_eq!(fill.corner_radii, [5.0, 6.0, 7.0, 8.0]);
        assert_eq!(fill.border_widths, [0.0; 4]);

        let ring = UiRectInstance::border_ring(
            [1.0, 2.0],
            [3.0, 4.0],
            [1.0; 4],
            [5.0; 4],
            [2.0, 3.0, 4.0, 5.0],
        );
        assert_eq!(ring.border_widths, [2.0, 3.0, 4.0, 5.0]);
    }

    #[test]
    fn shadow_instance_size() {
        assert_eq!(std::mem::size_of::<UiShadowInstance>(), 48);
    }

    #[test]
    fn shadow_instance_zeroed() {
        let inst = UiShadowInstance::zeroed();
        assert_eq!(inst.position, [0.0, 0.0]);
        assert_eq!(inst.size, [0.0, 0.0]);
        assert_eq!(inst.color, [0.0, 0.0, 0.0, 0.0]);
        assert_eq!(inst.corner_radius, 0.0);
        assert_eq!(inst.blur_radius, 0.0);
        assert_eq!(inst.inset, 0.0);
    }

    #[test]
    fn text_instance_zeroed() {
        let inst = UiTextInstance::zeroed();
        assert_eq!(inst.position, [0.0, 0.0]);
        assert_eq!(inst.uv_min, [0.0, 0.0]);
        assert_eq!(inst.uv_max, [0.0, 0.0]);
        assert_eq!(inst.color, [0.0, 0.0, 0.0, 0.0]);
    }
}
