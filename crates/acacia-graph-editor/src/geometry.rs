//! Canvas pan/zoom clamping and node port anchor layout geometry for the
//! graph editor projection.

/// Viewport pan and zoom state for a 2D graph canvas.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct GraphViewport {
    pub(crate) pan: [f32; 2],
    pub(crate) zoom: f32,
}

impl GraphViewport {
    pub(crate) const fn new(pan: [f32; 2], zoom: f32) -> Self {
        Self { pan, zoom }
    }

    pub(crate) fn set_clamped(&mut self, pan: [f32; 2], zoom: f32, min_zoom: f32, max_zoom: f32) {
        self.pan = pan;
        self.zoom = zoom.clamp(min_zoom, max_zoom);
    }
}

/// Node port-row metrics used to compute wire anchors inside a node box.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct GraphNodeBoxMetrics {
    port_top_offset: f32,
    port_row_height: f32,
}

impl GraphNodeBoxMetrics {
    pub(crate) const fn new(port_top_offset: f32, port_row_height: f32) -> Self {
        Self {
            port_top_offset,
            port_row_height,
        }
    }

    pub(crate) const fn port_y_in_node(self, node_y: f32, row: usize) -> f32 {
        node_y + self.port_top_offset + row as f32 * self.port_row_height
    }

    pub(crate) fn port_anchor(
        self,
        position: [f32; 2],
        size: [f32; 2],
        on_right: bool,
        row: Option<usize>,
    ) -> [f32; 2] {
        let x = position[0] + if on_right { size[0] } else { 0.0 };
        let y = row
            .map(|row| self.port_y_in_node(position[1], row))
            .unwrap_or(position[1] + size[1] * 0.5);
        [x, y]
    }
}

#[cfg(test)]
#[path = "tests/geometry.rs"]
mod tests;
