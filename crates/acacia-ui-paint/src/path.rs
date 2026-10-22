/// A vertex of a stroked vector path, in the same canvas coordinates as boxes.
///
/// The tessellator leaves a fringe around the stroke. Interpolating the point
/// on its centre line lets the fragment shader resolve coverage in screen
/// pixels, including round caps and joins, without a raster image.
#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct UiPathVertex {
    pub position: [f32; 2],
    pub center: [f32; 2],
    pub color: [f32; 4],
    pub radius: f32,
    pub padding: [f32; 3],
}
