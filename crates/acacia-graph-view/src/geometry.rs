//! Shared canvas pan/zoom projection and node/port box layout geometry used
//! by both the runtime graph viewer UI and the graph editor projection.

/// Viewport pan and zoom state for a 2D graph canvas.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GraphViewport {
    pub pan: [f32; 2],
    pub zoom: f32,
}

impl Default for GraphViewport {
    fn default() -> Self {
        Self {
            pan: [0.0, 0.0],
            zoom: 1.0,
        }
    }
}

impl GraphViewport {
    pub const fn new(pan: [f32; 2], zoom: f32) -> Self {
        Self { pan, zoom }
    }

    pub const fn canvas_transform(self, top_inset: f32) -> GraphCanvasTransform {
        GraphCanvasTransform {
            pan: self.pan,
            zoom: self.zoom,
            top_inset,
        }
    }

    pub fn set_clamped(&mut self, pan: [f32; 2], zoom: f32, min_zoom: f32, max_zoom: f32) {
        self.pan = pan;
        self.zoom = zoom.clamp(min_zoom, max_zoom);
    }
}

/// Affine screen transform mapping canvas-space points and rectangles into
/// viewport pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GraphCanvasTransform {
    pub pan: [f32; 2],
    pub zoom: f32,
    pub top_inset: f32,
}

impl GraphCanvasTransform {
    pub const fn new(pan: [f32; 2], zoom: f32, top_inset: f32) -> Self {
        Self { pan, zoom, top_inset }
    }

    pub const fn screen_point(self, point: [f32; 2]) -> [f32; 2] {
        [
            point[0] * self.zoom + self.pan[0],
            point[1] * self.zoom + self.pan[1] + self.top_inset,
        ]
    }

    pub const fn screen_rect(self, position: [f32; 2], size: [f32; 2]) -> [f32; 4] {
        let origin = self.screen_point(position);
        [origin[0], origin[1], size[0] * self.zoom, size[1] * self.zoom]
    }
}

/// Node header and port-row metrics used to compute node bands and wire anchors.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GraphNodeBoxMetrics {
    pub header_height: f32,
    pub port_top_offset: f32,
    pub port_row_height: f32,
}

impl GraphNodeBoxMetrics {
    pub const fn new(header_height: f32, port_top_offset: f32, port_row_height: f32) -> Self {
        Self {
            header_height,
            port_top_offset,
            port_row_height,
        }
    }

    pub const fn port_band_top(self, row: usize) -> f32 {
        self.header_height + row as f32 * self.port_row_height
    }

    pub const fn port_y_in_node(self, node_y: f32, row: usize) -> f32 {
        node_y + self.port_top_offset + row as f32 * self.port_row_height
    }

    pub fn port_anchor(self, position: [f32; 2], size: [f32; 2], on_right: bool, row: Option<usize>) -> [f32; 2] {
        let x = position[0] + if on_right { size[0] } else { 0.0 };
        let y = row
            .map(|row| self.port_y_in_node(position[1], row))
            .unwrap_or(position[1] + size[1] * 0.5);
        [x, y]
    }
}
