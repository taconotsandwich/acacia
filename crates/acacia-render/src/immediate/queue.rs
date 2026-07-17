use acacia_ecs::Resource;

use super::{ImmediatePrimitiveBatch, ImmediateVertex};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ImmediateDrawLayer {
    #[default]
    DepthTested,
    Overlay,
}

/// Resource for debug lines, gizmos, and editor overlays that bypass the
/// normal draw list pipeline.
///
/// Systems push primitives before Render. Render features snapshot each layer
/// for every camera, and PostRender clears both layers for the next frame.
pub struct ImmediateDrawQueue {
    depth_tested: ImmediatePrimitiveBatch,
    overlay: ImmediatePrimitiveBatch,
}

impl Resource for ImmediateDrawQueue {}

impl ImmediateDrawQueue {
    pub fn new() -> Self {
        Self {
            depth_tested: ImmediatePrimitiveBatch::new(),
            overlay: ImmediatePrimitiveBatch::new(),
        }
    }

    /// Push a single line segment (two endpoints with color).
    pub fn push_line(&mut self, start: [f32; 3], end: [f32; 3], color: [f32; 4]) {
        self.push_line_to(ImmediateDrawLayer::DepthTested, start, end, color);
    }

    pub fn push_overlay_line(&mut self, start: [f32; 3], end: [f32; 3], color: [f32; 4]) {
        self.push_line_to(ImmediateDrawLayer::Overlay, start, end, color);
    }

    pub fn push_line_to(
        &mut self,
        layer: ImmediateDrawLayer,
        start: [f32; 3],
        end: [f32; 3],
        color: [f32; 4],
    ) {
        let lines = &mut self.batch_mut(layer).lines;
        lines.push(ImmediateVertex::new(start, color));
        lines.push(ImmediateVertex::new(end, color));
    }

    /// Push a single colored vertex. Vertices are consumed as a line list
    /// (every pair of vertices forms a line segment).
    pub fn push_vertex(&mut self, position: [f32; 3], color: [f32; 4]) {
        self.push_vertex_to(ImmediateDrawLayer::DepthTested, position, color);
    }

    pub fn push_vertex_to(
        &mut self,
        layer: ImmediateDrawLayer,
        position: [f32; 3],
        color: [f32; 4],
    ) {
        self.batch_mut(layer)
            .lines
            .push(ImmediateVertex::new(position, color));
    }

    pub fn push_triangle(&mut self, a: [f32; 3], b: [f32; 3], c: [f32; 3], color: [f32; 4]) {
        self.push_triangle_to(ImmediateDrawLayer::DepthTested, a, b, c, color);
    }

    pub fn push_overlay_triangle(
        &mut self,
        a: [f32; 3],
        b: [f32; 3],
        c: [f32; 3],
        color: [f32; 4],
    ) {
        self.push_triangle_to(ImmediateDrawLayer::Overlay, a, b, c, color);
    }

    pub fn push_triangle_to(
        &mut self,
        layer: ImmediateDrawLayer,
        a: [f32; 3],
        b: [f32; 3],
        c: [f32; 3],
        color: [f32; 4],
    ) {
        let triangles = &mut self.batch_mut(layer).triangles;
        triangles.push(ImmediateVertex::new(a, color));
        triangles.push(ImmediateVertex::new(b, color));
        triangles.push(ImmediateVertex::new(c, color));
    }

    /// Push a wireframe box defined by min/max corners.
    pub fn push_wire_box(&mut self, min: [f32; 3], max: [f32; 3], color: [f32; 4]) {
        self.push_wire_box_to(ImmediateDrawLayer::DepthTested, min, max, color);
    }

    pub fn push_overlay_wire_box(&mut self, min: [f32; 3], max: [f32; 3], color: [f32; 4]) {
        self.push_wire_box_to(ImmediateDrawLayer::Overlay, min, max, color);
    }

    pub fn push_wire_box_to(
        &mut self,
        layer: ImmediateDrawLayer,
        min: [f32; 3],
        max: [f32; 3],
        color: [f32; 4],
    ) {
        let corners = [
            [min[0], min[1], min[2]],
            [max[0], min[1], min[2]],
            [max[0], max[1], min[2]],
            [min[0], max[1], min[2]],
            [min[0], min[1], max[2]],
            [max[0], min[1], max[2]],
            [max[0], max[1], max[2]],
            [min[0], max[1], max[2]],
        ];

        let edges: [(usize, usize); 12] = [
            (0, 1),
            (1, 2),
            (2, 3),
            (3, 0),
            (4, 5),
            (5, 6),
            (6, 7),
            (7, 4),
            (0, 4),
            (1, 5),
            (2, 6),
            (3, 7),
        ];

        for (a, b) in edges {
            self.push_line_to(layer, corners[a], corners[b], color);
        }
    }

    /// Number of vertices currently queued.
    pub fn vertex_count(&self) -> usize {
        self.depth_tested.vertex_count() + self.overlay.vertex_count()
    }

    /// Number of line segments across both draw layers.
    pub fn line_count(&self) -> usize {
        self.depth_tested.line_count() + self.overlay.line_count()
    }

    pub fn triangle_count(&self) -> usize {
        self.depth_tested.triangle_count() + self.overlay.triangle_count()
    }

    /// Read the depth-tested line vertex stream.
    pub fn vertices(&self) -> &[ImmediateVertex] {
        self.depth_tested.line_vertices()
    }

    pub fn batch(&self, layer: ImmediateDrawLayer) -> &ImmediatePrimitiveBatch {
        match layer {
            ImmediateDrawLayer::DepthTested => &self.depth_tested,
            ImmediateDrawLayer::Overlay => &self.overlay,
        }
    }

    /// Drain the depth-tested line vertex stream.
    pub fn drain(&mut self) -> Vec<ImmediateVertex> {
        let mut drained = Vec::with_capacity(self.depth_tested.lines.len());
        drained.append(&mut self.depth_tested.lines);
        drained
    }

    /// Whether the queue is empty.
    pub fn is_empty(&self) -> bool {
        self.depth_tested.is_empty() && self.overlay.is_empty()
    }

    /// Clear all queued vertices without returning them.
    pub fn clear(&mut self) {
        self.depth_tested.clear();
        self.overlay.clear();
    }

    fn batch_mut(&mut self, layer: ImmediateDrawLayer) -> &mut ImmediatePrimitiveBatch {
        match layer {
            ImmediateDrawLayer::DepthTested => &mut self.depth_tested,
            ImmediateDrawLayer::Overlay => &mut self.overlay,
        }
    }
}

impl Default for ImmediateDrawQueue {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_queue_is_empty() {
        let queue = ImmediateDrawQueue::new();
        assert!(queue.is_empty());
        assert_eq!(queue.vertex_count(), 0);
        assert_eq!(queue.line_count(), 0);
    }

    #[test]
    fn push_line_adds_two_vertices() {
        let mut queue = ImmediateDrawQueue::new();
        queue.push_line([0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 1.0, 1.0]);
        assert_eq!(queue.vertex_count(), 2);
        assert_eq!(queue.line_count(), 1);
    }

    #[test]
    fn push_vertex_adds_one() {
        let mut queue = ImmediateDrawQueue::new();
        queue.push_vertex([0.0, 0.0, 0.0], [1.0, 0.0, 0.0, 1.0]);
        assert_eq!(queue.vertex_count(), 1);
    }

    #[test]
    fn push_wire_box_adds_24_vertices() {
        let mut queue = ImmediateDrawQueue::new();
        queue.push_wire_box([-1.0, -1.0, -1.0], [1.0, 1.0, 1.0], [0.0, 1.0, 0.0, 1.0]);
        assert_eq!(queue.vertex_count(), 24);
        assert_eq!(queue.line_count(), 12);
    }

    #[test]
    fn drain_returns_vertices_and_clears() {
        let mut queue = ImmediateDrawQueue::new();
        queue.depth_tested.lines.reserve(8);
        let capacity = queue.depth_tested.lines.capacity();
        queue.push_line([0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 1.0, 1.0]);
        let verts = queue.drain();
        assert_eq!(verts.len(), 2);
        assert!(queue.is_empty());
        assert_eq!(queue.depth_tested.lines.capacity(), capacity);
    }

    #[test]
    fn clear_empties_queue() {
        let mut queue = ImmediateDrawQueue::new();
        queue.push_line([0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 1.0, 1.0]);
        queue.clear();
        assert!(queue.is_empty());
    }

    #[test]
    fn vertex_data_is_correct() {
        let mut queue = ImmediateDrawQueue::new();
        queue.push_line([1.0, 2.0, 3.0], [4.0, 5.0, 6.0], [0.5, 0.6, 0.7, 0.8]);
        let verts = queue.vertices();
        assert_eq!(verts[0].position, [1.0, 2.0, 3.0]);
        assert_eq!(verts[0].color, [0.5, 0.6, 0.7, 0.8]);
        assert_eq!(verts[1].position, [4.0, 5.0, 6.0]);
        assert_eq!(verts[1].color, [0.5, 0.6, 0.7, 0.8]);
    }
}
