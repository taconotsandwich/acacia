use acacia_ecs::Resource;

/// A colored vertex for immediate-mode drawing (debug lines, gizmos, etc.).
#[derive(Debug, Clone, Copy)]
pub struct ImmediateVertex {
    pub position: [f32; 3],
    pub color: [f32; 4],
}

/// Resource for debug lines, gizmos, and editor overlays that bypass the
/// normal draw list pipeline.
///
/// Systems push line segments and colored vertices during PreRender. A
/// dedicated render graph pass drains the queue during Render.
pub struct ImmediateDrawQueue {
    vertices: Vec<ImmediateVertex>,
}

impl Resource for ImmediateDrawQueue {}

impl ImmediateDrawQueue {
    pub fn new() -> Self {
        Self {
            vertices: Vec::new(),
        }
    }

    /// Push a single line segment (two endpoints with color).
    pub fn push_line(&mut self, start: [f32; 3], end: [f32; 3], color: [f32; 4]) {
        self.vertices.push(ImmediateVertex {
            position: start,
            color,
        });
        self.vertices.push(ImmediateVertex {
            position: end,
            color,
        });
    }

    /// Push a single colored vertex. Vertices are consumed as a line list
    /// (every pair of vertices forms a line segment).
    pub fn push_vertex(&mut self, position: [f32; 3], color: [f32; 4]) {
        self.vertices.push(ImmediateVertex { position, color });
    }

    /// Push a wireframe box defined by min/max corners.
    pub fn push_wire_box(&mut self, min: [f32; 3], max: [f32; 3], color: [f32; 4]) {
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
            self.push_line(corners[a], corners[b], color);
        }
    }

    /// Number of vertices currently queued.
    pub fn vertex_count(&self) -> usize {
        self.vertices.len()
    }

    /// Number of line segments (vertex_count / 2).
    pub fn line_count(&self) -> usize {
        self.vertices.len() / 2
    }

    /// Read the queued vertices.
    pub fn vertices(&self) -> &[ImmediateVertex] {
        &self.vertices
    }

    /// Drain all queued vertices, resetting the queue for the next frame.
    pub fn drain(&mut self) -> Vec<ImmediateVertex> {
        let mut drained = Vec::with_capacity(self.vertices.len());
        drained.extend(self.vertices.drain(..));
        drained
    }

    /// Whether the queue is empty.
    pub fn is_empty(&self) -> bool {
        self.vertices.is_empty()
    }

    /// Clear all queued vertices without returning them.
    pub fn clear(&mut self) {
        self.vertices.clear();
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
        queue.vertices.reserve(8);
        let capacity = queue.vertices.capacity();
        queue.push_line([0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 1.0, 1.0]);
        let verts = queue.drain();
        assert_eq!(verts.len(), 2);
        assert!(queue.is_empty());
        assert_eq!(queue.vertices.capacity(), capacity);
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
