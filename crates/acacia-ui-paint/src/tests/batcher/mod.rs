use super::*;
use crate::instance::{UIImageInstance, UIImagePlacement, UIImageSource, UIRectInstance, UITextInstance};
use acacia_ui_api::UIImageSampler;

#[test]
fn empty_paint_list_produces_no_batches() {
    let list = PaintList::new();
    let painter = UIPainter::new();
    let draw_list = build_draw_list(&list, &painter);
    assert!(draw_list.batches.is_empty());
}

#[test]
fn rects_only_single_batch() {
    let mut list = PaintList::new();
    list.rects.push(UIRectInstance::fill(
        [0.0, 0.0],
        [100.0, 50.0],
        [1.0, 0.0, 0.0, 1.0],
        [4.0; 4],
    ));
    list.rects
        .push(UIRectInstance::solid([10.0, 10.0], [80.0, 30.0], [0.0, 1.0, 0.0, 1.0]));

    let painter = UIPainter::new();
    let draw_list = build_draw_list(&list, &painter);
    assert_eq!(draw_list.batches.len(), 1);
    assert_eq!(draw_list.batches[0].kind, BatchKind::Rect);
    assert_eq!(draw_list.batches[0].instance_count, 2);
    assert_eq!(draw_list.rect_instances.len(), 2);
}

#[test]
fn text_only_single_batch() {
    let mut list = PaintList::new();
    list.text.push(UITextInstance {
        position: [10.0, 10.0],
        size: [8.0, 12.0],
        uv_min: [0.0, 0.0],
        uv_max: [0.1, 0.1],
        color: [1.0; 4],
    });

    let painter = UIPainter::new();
    let draw_list = build_draw_list(&list, &painter);
    assert_eq!(draw_list.batches.len(), 1);
    assert_eq!(draw_list.batches[0].kind, BatchKind::Text);
    assert_eq!(draw_list.batches[0].instance_count, 1);
    assert_eq!(draw_list.text_instances.len(), 1);
}

#[test]
fn images_split_batches_by_key() {
    let mut list = PaintList::new();
    list.images.push(UIImageInstance {
        source: UIImageSource::Asset("ui/a.png".to_string()),
        instance: UITextInstance {
            position: [0.0, 0.0],
            size: [8.0, 8.0],
            uv_min: [0.0, 0.0],
            uv_max: [1.0, 1.0],
            color: [1.0; 4],
        },
        placement: UIImagePlacement::Authored,
        sampler: UIImageSampler::default(),
    });
    list.images.push(UIImageInstance {
        source: UIImageSource::Asset("ui/b.png".to_string()),
        instance: UITextInstance {
            position: [8.0, 0.0],
            size: [8.0, 8.0],
            uv_min: [0.0, 0.0],
            uv_max: [1.0, 1.0],
            color: [1.0; 4],
        },
        placement: UIImagePlacement::Authored,
        sampler: UIImageSampler::default(),
    });

    let painter = UIPainter::new();
    let draw_list = build_draw_list(&list, &painter);
    assert_eq!(draw_list.batches.len(), 2);
    assert_eq!(draw_list.batches[0].kind, BatchKind::Image);
    assert_eq!(
        draw_list.batches[0].image_source.as_ref().unwrap().asset_key(),
        Some("ui/a.png")
    );
    assert_eq!(draw_list.batches[1].kind, BatchKind::Image);
    assert_eq!(
        draw_list.batches[1].image_source.as_ref().unwrap().asset_key(),
        Some("ui/b.png")
    );
    assert_eq!(draw_list.image_instances.len(), 2);
}

/// A batch binds a source *and* a sampler policy, so one image drawn smooth
/// and then pixelated cannot coalesce: the two draws read the same texture
/// through different samplers, which is a different bind group.
#[test]
fn images_split_batches_by_sampler() {
    let mut list = PaintList::new();
    for (x, sampler) in [
        (0.0, UIImageSampler::Smooth),
        (8.0, UIImageSampler::Pixelated),
        (16.0, UIImageSampler::Pixelated),
    ] {
        list.images.push(UIImageInstance {
            source: UIImageSource::Asset("ui/a.png".to_string()),
            instance: UITextInstance {
                position: [x, 0.0],
                size: [8.0, 8.0],
                uv_min: [0.0, 0.0],
                uv_max: [1.0, 1.0],
                color: [1.0; 4],
            },
            placement: UIImagePlacement::Authored,
            sampler,
        });
    }

    let painter = UIPainter::new();
    let draw_list = build_draw_list(&list, &painter);
    assert_eq!(
        draw_list
            .batches
            .iter()
            .map(|batch| (batch.image_sampler, batch.instance_count))
            .collect::<Vec<_>>(),
        vec![(UIImageSampler::Smooth, 1), (UIImageSampler::Pixelated, 2)],
        "the policy splits the batch, and a run of one policy still coalesces"
    );
    assert!(
        draw_list
            .batches
            .iter()
            .all(|batch| batch.image_source.as_ref().unwrap().asset_key() == Some("ui/a.png")),
        "over one source: {:?}",
        draw_list.batches
    );
}

#[test]
fn mixed_rects_and_text_two_batches() {
    let mut list = PaintList::new();
    list.rects
        .push(UIRectInstance::solid([0.0, 0.0], [100.0, 50.0], [1.0; 4]));
    list.rects
        .push(UIRectInstance::fill([10.0, 10.0], [80.0, 30.0], [0.5; 4], [2.0; 4]));
    list.rects
        .push(UIRectInstance::solid([20.0, 20.0], [60.0, 20.0], [0.2; 4]));
    list.text.push(UITextInstance {
        position: [5.0, 5.0],
        size: [8.0, 12.0],
        uv_min: [0.0, 0.0],
        uv_max: [0.1, 0.1],
        color: [1.0; 4],
    });
    list.text.push(UITextInstance {
        position: [15.0, 5.0],
        size: [8.0, 12.0],
        uv_min: [0.1, 0.0],
        uv_max: [0.2, 0.1],
        color: [1.0; 4],
    });

    let painter = UIPainter::new();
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
    list.rects
        .push(UIRectInstance::solid([0.0, 0.0], [50.0, 50.0], [1.0; 4]));

    let mut painter = UIPainter::new();
    painter.push_clip(10.0, 20.0, 100.0, 80.0);

    let draw_list = build_draw_list(&list, &painter);
    assert_eq!(draw_list.batches.len(), 1);
    assert_eq!(draw_list.scissor(&draw_list.batches[0]), Some([10, 20, 100, 80]));
}
