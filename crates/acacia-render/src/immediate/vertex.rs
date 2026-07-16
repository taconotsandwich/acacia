/// A colored vertex for immediate-mode drawing (debug lines, gizmos, etc.).
#[derive(Debug, Clone, Copy)]
pub struct ImmediateVertex {
    pub position: [f32; 3],
    pub color: [f32; 4],
}
