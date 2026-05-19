use crate::batch::{BatchKind, UiBatch, UiDrawList};
use crate::paint_list::PaintList;
use crate::painter::UiPainter;

/// Build a `UiDrawList` from a `PaintList` and the painter's current scissor state.
///
/// Sequential batching: all rect instances first, then all text instances.
/// Batches break on scissor changes.
pub fn build_draw_list(paint_list: &PaintList, painter: &UiPainter) -> UiDrawList {
    let mut draw_list = UiDrawList::new();
    let scissor = painter.current_scissor();

    // Shadows rendered before rects so outset shadows appear behind elements
    if !paint_list.shadows.is_empty() {
        draw_list.batches.push(UiBatch {
            kind: BatchKind::Shadow,
            instance_start: 0,
            instance_count: paint_list.shadows.len() as u32,
            scissor,
        });
        draw_list
            .shadow_instances
            .extend_from_slice(&paint_list.shadows);
    }

    if !paint_list.rects.is_empty() {
        draw_list.batches.push(UiBatch {
            kind: BatchKind::Rect,
            instance_start: 0,
            instance_count: paint_list.rects.len() as u32,
            scissor,
        });
        draw_list
            .rect_instances
            .extend_from_slice(&paint_list.rects);
    }

    if !paint_list.text.is_empty() {
        draw_list.batches.push(UiBatch {
            kind: BatchKind::Text,
            instance_start: 0,
            instance_count: paint_list.text.len() as u32,
            scissor,
        });
        draw_list.text_instances.extend_from_slice(&paint_list.text);
    }

    if !paint_list.images.is_empty() {
        draw_list.batches.push(UiBatch {
            kind: BatchKind::Image,
            instance_start: 0,
            instance_count: paint_list.images.len() as u32,
            scissor,
        });
        draw_list
            .image_instances
            .extend_from_slice(&paint_list.images);
    }

    draw_list
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::instance::{UiRectInstance, UiTextInstance};

    #[test]
    fn empty_paint_list_produces_no_batches() {
        let list = PaintList::new();
        let painter = UiPainter::new();
        let draw_list = build_draw_list(&list, &painter);
        assert!(draw_list.batches.is_empty());
    }

    #[test]
    fn rects_only_single_batch() {
        let mut list = PaintList::new();
        list.rects.push(UiRectInstance {
            position: [0.0, 0.0],
            size: [100.0, 50.0],
            color: [1.0, 0.0, 0.0, 1.0],
            corner_radius: 4.0,
            _padding: [0.0; 3],
        });
        list.rects.push(UiRectInstance {
            position: [10.0, 10.0],
            size: [80.0, 30.0],
            color: [0.0, 1.0, 0.0, 1.0],
            corner_radius: 0.0,
            _padding: [0.0; 3],
        });

        let painter = UiPainter::new();
        let draw_list = build_draw_list(&list, &painter);
        assert_eq!(draw_list.batches.len(), 1);
        assert_eq!(draw_list.batches[0].kind, BatchKind::Rect);
        assert_eq!(draw_list.batches[0].instance_count, 2);
        assert_eq!(draw_list.rect_instances.len(), 2);
    }

    #[test]
    fn text_only_single_batch() {
        let mut list = PaintList::new();
        list.text.push(UiTextInstance {
            position: [10.0, 10.0],
            size: [8.0, 12.0],
            uv_min: [0.0, 0.0],
            uv_max: [0.1, 0.1],
            color: [1.0; 4],
        });

        let painter = UiPainter::new();
        let draw_list = build_draw_list(&list, &painter);
        assert_eq!(draw_list.batches.len(), 1);
        assert_eq!(draw_list.batches[0].kind, BatchKind::Text);
        assert_eq!(draw_list.batches[0].instance_count, 1);
        assert_eq!(draw_list.text_instances.len(), 1);
    }

    #[test]
    fn mixed_rects_and_text_two_batches() {
        let mut list = PaintList::new();
        list.rects.push(UiRectInstance {
            position: [0.0, 0.0],
            size: [100.0, 50.0],
            color: [1.0; 4],
            corner_radius: 0.0,
            _padding: [0.0; 3],
        });
        list.rects.push(UiRectInstance {
            position: [10.0, 10.0],
            size: [80.0, 30.0],
            color: [0.5; 4],
            corner_radius: 2.0,
            _padding: [0.0; 3],
        });
        list.rects.push(UiRectInstance {
            position: [20.0, 20.0],
            size: [60.0, 20.0],
            color: [0.2; 4],
            corner_radius: 0.0,
            _padding: [0.0; 3],
        });
        list.text.push(UiTextInstance {
            position: [5.0, 5.0],
            size: [8.0, 12.0],
            uv_min: [0.0, 0.0],
            uv_max: [0.1, 0.1],
            color: [1.0; 4],
        });
        list.text.push(UiTextInstance {
            position: [15.0, 5.0],
            size: [8.0, 12.0],
            uv_min: [0.1, 0.0],
            uv_max: [0.2, 0.1],
            color: [1.0; 4],
        });

        let painter = UiPainter::new();
        let draw_list = build_draw_list(&list, &painter);
        assert_eq!(draw_list.batches.len(), 2);
        assert_eq!(draw_list.batches[0].kind, BatchKind::Rect);
        assert_eq!(draw_list.batches[0].instance_count, 3);
        assert_eq!(draw_list.batches[1].kind, BatchKind::Text);
        assert_eq!(draw_list.batches[1].instance_count, 2);
        assert_eq!(draw_list.rect_instances.len(), 3);
        assert_eq!(draw_list.text_instances.len(), 2);
    }

    #[test]
    fn scissor_propagated_to_batches() {
        let mut list = PaintList::new();
        list.rects.push(UiRectInstance {
            position: [0.0, 0.0],
            size: [50.0, 50.0],
            color: [1.0; 4],
            corner_radius: 0.0,
            _padding: [0.0; 3],
        });

        let mut painter = UiPainter::new();
        painter.push_clip(10.0, 20.0, 100.0, 80.0);

        let draw_list = build_draw_list(&list, &painter);
        assert_eq!(draw_list.batches.len(), 1);
        assert_eq!(draw_list.batches[0].scissor, Some([10, 20, 100, 80]));
    }
}
