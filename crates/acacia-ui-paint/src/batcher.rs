use acacia_ui_api::UIImageSampler;

use crate::batch::{BatchKind, UIBatch, UIDrawList};
use crate::instance::UIImageSource;
use crate::paint_list::PaintList;
use crate::painter::UIPainter;

/// Build a `UIDrawList` from a `PaintList` and the clip the painter is under.
///
/// Sequential batching: all rect instances first, then all text instances. The
/// list carries the painter's clips so its batches can name the one they were
/// emitted under.
pub fn build_draw_list(paint_list: &PaintList, painter: &UIPainter) -> UIDrawList {
    let mut draw_list = UIDrawList::new();
    draw_list.clips = painter.clips().clone();
    let clip = painter.current_clip();

    // Shadows rendered before rects so outset shadows appear behind elements
    if !paint_list.shadows.is_empty() {
        draw_list.batches.push(UIBatch {
            kind: BatchKind::Shadow,
            instance_start: 0,
            instance_count: paint_list.shadows.len() as u32,
            clip,
            image_source: None,
            image_sampler: UIImageSampler::default(),
            transform: None,
            view_slot: 0,
        });
        draw_list.shadow_instances.extend_from_slice(&paint_list.shadows);
    }

    if !paint_list.rects.is_empty() {
        draw_list.batches.push(UIBatch {
            kind: BatchKind::Rect,
            instance_start: 0,
            instance_count: paint_list.rects.len() as u32,
            clip,
            image_source: None,
            image_sampler: UIImageSampler::default(),
            transform: None,
            view_slot: 0,
        });
        draw_list.rect_instances.extend_from_slice(&paint_list.rects);
    }

    if !paint_list.text.is_empty() {
        draw_list.batches.push(UIBatch {
            kind: BatchKind::Text,
            instance_start: 0,
            instance_count: paint_list.text.len() as u32,
            clip,
            image_source: None,
            image_sampler: UIImageSampler::default(),
            transform: None,
            view_slot: 0,
        });
        draw_list.text_instances.extend_from_slice(&paint_list.text);
    }

    // An image batch is one bind group, and a bind group is a texture *and* a
    // sampler, so a run breaks when either half changes.
    let mut image_start = 0u32;
    let mut binding: Option<(&UIImageSource, UIImageSampler)> = None;
    for image in &paint_list.images {
        let this = (&image.source, image.sampler);
        match binding {
            None => binding = Some(this),
            Some(open) if open == this => {}
            Some((source, sampler)) => {
                let image_end = draw_list.image_instances.len() as u32;
                draw_list.batches.push(UIBatch {
                    kind: BatchKind::Image,
                    instance_start: image_start,
                    instance_count: image_end - image_start,
                    clip,
                    image_source: Some(source.clone()),
                    image_sampler: sampler,
                    transform: None,
                    view_slot: 0,
                });
                image_start = image_end;
                binding = Some(this);
            }
        }
        draw_list.image_instances.push(crate::UIImageDrawInstance {
            instance: image.instance,
            placement: image.placement,
        });
    }

    if let Some((source, sampler)) = binding {
        let image_end = draw_list.image_instances.len() as u32;
        draw_list.batches.push(UIBatch {
            kind: BatchKind::Image,
            instance_start: image_start,
            instance_count: image_end - image_start,
            clip,
            image_source: Some(source.clone()),
            image_sampler: sampler,
            transform: None,
            view_slot: 0,
        });
    }

    draw_list
}

#[cfg(test)]
#[path = "tests/batcher/mod.rs"]
mod tests;
