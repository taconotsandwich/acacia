/// A colored vertex for immediate-mode drawing (debug lines, gizmos, etc.).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct ImmediateVertex {
    pub position: [f32; 3],
    pub color: [f32; 4],
}

impl ImmediateVertex {
    pub const fn new(position: [f32; 3], color: [f32; 4]) -> Self {
        Self { position, color }
    }
}

const _: () = assert!(std::mem::size_of::<ImmediateVertex>() == 28);
