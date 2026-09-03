use crate::batch::{BatchKind, UiBatch, UiDrawList};
use crate::instance::UiImageSource;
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
            image_source: None,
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
            image_source: None,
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
            image_source: None,
        });
        draw_list.text_instances.extend_from_slice(&paint_list.text);
    }

    let mut image_start = 0u32;
    let mut image_source: Option<&UiImageSource> = None;
    for image in &paint_list.images {
        if image_source.is_none() {
            image_source = Some(&image.source);
        } else if image_source != Some(&image.source) {
            let image_end = draw_list.image_instances.len() as u32;
            draw_list.batches.push(UiBatch {
                kind: BatchKind::Image,
                instance_start: image_start,
                instance_count: image_end - image_start,
                scissor,
                image_source: image_source.cloned(),
            });
            image_start = image_end;
            image_source = Some(&image.source);
        }
        draw_list.image_instances.push(crate::UiImageDrawInstance {
            instance: image.instance,
            background: image.background,
        });
    }

    if let Some(source) = image_source {
        let image_end = draw_list.image_instances.len() as u32;
        draw_list.batches.push(UiBatch {
            kind: BatchKind::Image,
            instance_start: image_start,
            instance_count: image_end - image_start,
            scissor,
            image_source: Some(source.clone()),
        });
    }

    draw_list
}

#[cfg(test)]
#[path = "tests/batcher/mod.rs"]
mod tests;
