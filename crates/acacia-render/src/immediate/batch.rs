use super::ImmediateVertex;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ImmediatePrimitiveBatch {
    pub(crate) lines: Vec<ImmediateVertex>,
    pub(crate) triangles: Vec<ImmediateVertex>,
}

impl ImmediatePrimitiveBatch {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn line_vertices(&self) -> &[ImmediateVertex] {
        &self.lines
    }

    pub fn triangle_vertices(&self) -> &[ImmediateVertex] {
        &self.triangles
    }

    pub fn line_count(&self) -> usize {
        self.lines.len() / 2
    }

    pub fn triangle_count(&self) -> usize {
        self.triangles.len() / 3
    }

    pub fn vertex_count(&self) -> usize {
        self.lines.len() + self.triangles.len()
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty() && self.triangles.is_empty()
    }

    pub fn clear(&mut self) {
        self.lines.clear();
        self.triangles.clear();
    }
}
