use super::*;

#[test]
fn new_paint_list_is_empty() {
    let list = PaintList::new();
    assert!(list.rects.is_empty());
    assert!(list.text.is_empty());
    assert!(list.shadows.is_empty());
}

#[test]
fn clear_removes_all_entries() {
    let mut list = PaintList::new();
    list.rects.push(UiRectInstance::solid(
        [0.0, 0.0],
        [100.0, 50.0],
        [1.0, 0.0, 0.0, 1.0],
    ));
    list.text.push(UiTextInstance {
        position: [10.0, 10.0],
        size: [8.0, 12.0],
        uv_min: [0.0, 0.0],
        uv_max: [0.1, 0.1],
        color: [1.0, 1.0, 1.0, 1.0],
    });
    assert_eq!(list.rects.len(), 1);
    assert_eq!(list.text.len(), 1);

    list.clear();
    assert!(list.rects.is_empty());
    assert!(list.text.is_empty());
    assert!(list.shadows.is_empty());
}
