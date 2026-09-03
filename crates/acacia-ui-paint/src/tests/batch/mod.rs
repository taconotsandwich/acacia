use super::*;

#[test]
fn new_draw_list_is_empty() {
    let list = UiDrawList::new();
    assert!(list.batches.is_empty());
    assert!(list.rect_instances.is_empty());
    assert!(list.text_instances.is_empty());
    assert!(list.shadow_instances.is_empty());
    assert!(list.image_instances.is_empty());
}

#[test]
fn clear_resets_draw_list() {
    let mut list = UiDrawList::new();
    list.batches.push(UiBatch {
        kind: BatchKind::Rect,
        instance_start: 0,
        instance_count: 1,
        scissor: None,
        image_source: None,
        image_sampler: UiImageSampler::default(),
    });
    list.rect_instances
        .push(UiRectInstance::solid([0.0, 0.0], [10.0, 10.0], [1.0; 4]));
    list.clear();
    assert!(list.batches.is_empty());
    assert!(list.rect_instances.is_empty());
}
