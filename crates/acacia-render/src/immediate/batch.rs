use super::ImmediateVertex;
use crate::camera::scene_referred_scale;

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

    pub(super) fn compensate_rgb_for_exposure(&mut self, exposure_multiplier: f32) {
        let scale = scene_referred_scale(exposure_multiplier);
        if scale == 1.0 {
            return;
        }

        for vertex in self.lines.iter_mut().chain(self.triangles.iter_mut()) {
            for component in &mut vertex.color[..3] {
                *component *= scale;
            }
        }
    }
}
