use crate::instance::{UiImageInstance, UiRectInstance, UiShadowInstance, UiTextInstance};
use crate::paint_list::PaintList;

pub struct UiPainter {
    clip_stack: Vec<[f32; 4]>,
}

impl UiPainter {
    pub fn new() -> Self {
        Self {
            clip_stack: Vec::new(),
        }
    }

    pub fn push_clip(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let new_clip = [x, y, w, h];
        let effective = if let Some(&parent) = self.clip_stack.last() {
            intersect_rect(parent, new_clip).unwrap_or([0.0, 0.0, 0.0, 0.0])
        } else {
            new_clip
        };
        self.clip_stack.push(effective);
    }

    pub fn pop_clip(&mut self) {
        self.clip_stack.pop();
    }

    pub fn current_scissor(&self) -> Option<[u32; 4]> {
        self.clip_stack.last().map(|clip| {
            [
                clip[0].max(0.0) as u32,
                clip[1].max(0.0) as u32,
                clip[2].max(0.0) as u32,
                clip[3].max(0.0) as u32,
            ]
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn emit_rect(
        &self,
        list: &mut PaintList,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        color: [f32; 4],
        corner_radius: f32,
    ) {
        if color[3] <= 0.0 || w <= 0.0 || h <= 0.0 {
            return;
        }
        if let Some(clip) = self.clip_stack.last() {
            if intersect_rect(*clip, [x, y, w, h]).is_none() {
                return;
            }
        }
        list.rects.push(UiRectInstance {
            position: [x, y],
            size: [w, h],
            color,
            corner_radius,
            _padding: [0.0; 3],
        });
    }

    #[allow(clippy::too_many_arguments)]
    pub fn emit_shadow(
        &self,
        list: &mut PaintList,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        color: [f32; 4],
        corner_radius: f32,
        blur_radius: f32,
        inset: f32,
    ) {
        if color[3] <= 0.0 || w <= 0.0 || h <= 0.0 {
            return;
        }
        if let Some(clip) = self.clip_stack.last() {
            if intersect_rect(*clip, [x, y, w, h]).is_none() {
                return;
            }
        }
        list.shadows.push(UiShadowInstance {
            position: [x, y],
            size: [w, h],
            color,
            corner_radius,
            blur_radius,
            inset,
            _padding: 0.0,
        });
    }

    #[allow(clippy::too_many_arguments)]
    pub fn emit_text_glyph(
        &self,
        list: &mut PaintList,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        uv_min: [f32; 2],
        uv_max: [f32; 2],
        color: [f32; 4],
    ) {
        if color[3] <= 0.0 || w <= 0.0 || h <= 0.0 {
            return;
        }
        if let Some(clip) = self.clip_stack.last() {
            if intersect_rect(*clip, [x, y, w, h]).is_none() {
                return;
            }
        }
        list.text.push(UiTextInstance {
            position: [x, y],
            size: [w, h],
            uv_min,
            uv_max,
            color,
        });
    }

    #[allow(clippy::too_many_arguments)]
    pub fn emit_image(
        &self,
        list: &mut PaintList,
        key: impl Into<String>,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        uv_min: [f32; 2],
        uv_max: [f32; 2],
        color: [f32; 4],
    ) {
        if color[3] <= 0.0 || w <= 0.0 || h <= 0.0 {
            return;
        }
        if let Some(clip) = self.clip_stack.last() {
            if intersect_rect(*clip, [x, y, w, h]).is_none() {
                return;
            }
        }
        list.images.push(UiImageInstance {
            key: key.into(),
            instance: UiTextInstance {
                position: [x, y],
                size: [w, h],
                uv_min,
                uv_max,
                color,
            },
        });
    }

    pub fn reset(&mut self) {
        self.clip_stack.clear();
    }
}

impl Default for UiPainter {
    fn default() -> Self {
        Self::new()
    }
}

fn intersect_rect(a: [f32; 4], b: [f32; 4]) -> Option<[f32; 4]> {
    let x = a[0].max(b[0]);
    let y = a[1].max(b[1]);
    let r = (a[0] + a[2]).min(b[0] + b[2]);
    let bot = (a[1] + a[3]).min(b[1] + b[3]);
    if r > x && bot > y {
        Some([x, y, r - x, bot - y])
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intersect_overlapping_rects() {
        let result = intersect_rect([0.0, 0.0, 100.0, 100.0], [50.0, 50.0, 100.0, 100.0]);
        let r = result.unwrap();
        assert!((r[0] - 50.0).abs() < f32::EPSILON);
        assert!((r[1] - 50.0).abs() < f32::EPSILON);
        assert!((r[2] - 50.0).abs() < f32::EPSILON);
        assert!((r[3] - 50.0).abs() < f32::EPSILON);
    }

    #[test]
    fn intersect_non_overlapping_returns_none() {
        let result = intersect_rect([0.0, 0.0, 50.0, 50.0], [100.0, 100.0, 50.0, 50.0]);
        assert!(result.is_none());
    }

    #[test]
    fn intersect_touching_edge_returns_none() {
        let result = intersect_rect([0.0, 0.0, 50.0, 50.0], [50.0, 0.0, 50.0, 50.0]);
        assert!(result.is_none());
    }

    #[test]
    fn intersect_contained_rect() {
        let result = intersect_rect([0.0, 0.0, 200.0, 200.0], [50.0, 50.0, 50.0, 50.0]);
        let r = result.unwrap();
        assert!((r[0] - 50.0).abs() < f32::EPSILON);
        assert!((r[1] - 50.0).abs() < f32::EPSILON);
        assert!((r[2] - 50.0).abs() < f32::EPSILON);
        assert!((r[3] - 50.0).abs() < f32::EPSILON);
    }

    #[test]
    fn clip_stack_intersection() {
        let mut painter = UiPainter::new();
        painter.push_clip(0.0, 0.0, 200.0, 200.0);
        painter.push_clip(100.0, 100.0, 200.0, 200.0);

        let scissor = painter.current_scissor().unwrap();
        assert_eq!(scissor, [100, 100, 100, 100]);
    }

    #[test]
    fn clip_stack_non_overlapping() {
        let mut painter = UiPainter::new();
        painter.push_clip(0.0, 0.0, 50.0, 50.0);
        painter.push_clip(100.0, 100.0, 50.0, 50.0);

        let scissor = painter.current_scissor().unwrap();
        assert_eq!(scissor, [0, 0, 0, 0]);
    }

    #[test]
    fn pop_clip_restores_previous() {
        let mut painter = UiPainter::new();
        painter.push_clip(0.0, 0.0, 800.0, 600.0);
        painter.push_clip(100.0, 100.0, 200.0, 200.0);
        painter.pop_clip();

        let scissor = painter.current_scissor().unwrap();
        assert_eq!(scissor, [0, 0, 800, 600]);
    }

    #[test]
    fn no_clip_returns_none() {
        let painter = UiPainter::new();
        assert!(painter.current_scissor().is_none());
    }

    #[test]
    fn emit_rect_accumulates() {
        let painter = UiPainter::new();
        let mut list = PaintList::new();
        painter.emit_rect(
            &mut list,
            10.0,
            20.0,
            100.0,
            50.0,
            [1.0, 0.0, 0.0, 1.0],
            4.0,
        );
        painter.emit_rect(&mut list, 50.0, 60.0, 80.0, 30.0, [0.0, 1.0, 0.0, 1.0], 0.0);
        painter.emit_rect(&mut list, 0.0, 0.0, 10.0, 10.0, [0.0, 0.0, 1.0, 1.0], 2.0);
        assert_eq!(list.rects.len(), 3);
    }

    #[test]
    fn emit_text_glyph_accumulates() {
        let painter = UiPainter::new();
        let mut list = PaintList::new();
        painter.emit_text_glyph(
            &mut list,
            10.0,
            10.0,
            8.0,
            12.0,
            [0.0, 0.0],
            [0.1, 0.1],
            [1.0, 1.0, 1.0, 1.0],
        );
        painter.emit_text_glyph(
            &mut list,
            20.0,
            10.0,
            8.0,
            12.0,
            [0.1, 0.0],
            [0.2, 0.1],
            [1.0, 1.0, 1.0, 1.0],
        );
        assert_eq!(list.text.len(), 2);
    }

    #[test]
    fn emit_rect_skips_transparent() {
        let painter = UiPainter::new();
        let mut list = PaintList::new();
        painter.emit_rect(&mut list, 0.0, 0.0, 10.0, 10.0, [1.0, 0.0, 0.0, 0.0], 0.0);
        assert!(list.rects.is_empty());
    }

    #[test]
    fn emit_rect_skips_zero_size() {
        let painter = UiPainter::new();
        let mut list = PaintList::new();
        painter.emit_rect(&mut list, 0.0, 0.0, 0.0, 10.0, [1.0, 0.0, 0.0, 1.0], 0.0);
        assert!(list.rects.is_empty());
    }

    #[test]
    fn emit_rect_clips_outside() {
        let mut painter = UiPainter::new();
        painter.push_clip(0.0, 0.0, 100.0, 100.0);
        let mut list = PaintList::new();
        painter.emit_rect(&mut list, 200.0, 200.0, 50.0, 50.0, [1.0; 4], 0.0);
        assert!(list.rects.is_empty());
    }

    #[test]
    fn reset_clears_clip_stack() {
        let mut painter = UiPainter::new();
        painter.push_clip(0.0, 0.0, 100.0, 100.0);
        painter.reset();
        assert!(painter.current_scissor().is_none());
    }
}
