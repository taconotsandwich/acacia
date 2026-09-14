use super::*;

#[test]
fn captured_pointer_resolves_relative_rows_and_clamps_both_drop_boundaries() {
    assert_eq!(
        tree_drop_target(3, -100.0, 20.0, 5),
        Some(TreeDropTarget {
            index: 0,
            zone: TreeDropZone::Before
        })
    );
    assert_eq!(
        tree_drop_target(3, 100.0, 20.0, 5),
        Some(TreeDropTarget {
            index: 4,
            zone: TreeDropZone::After
        })
    );
    for (y, zone) in [
        (2.0, TreeDropZone::Before),
        (10.0, TreeDropZone::Inside),
        (18.0, TreeDropZone::After),
    ] {
        assert_eq!(
            tree_drop_target(3, y - 20.0, 20.0, 5),
            Some(TreeDropTarget { index: 2, zone })
        );
    }
}

#[test]
fn invalid_geometry_and_empty_lists_have_no_drop_target() {
    for (y, height, count) in [
        (0.0, 20.0, 0),
        (0.0, 0.0, 5),
        (0.0, -1.0, 5),
        (f32::NAN, 20.0, 5),
        (0.0, f32::INFINITY, 5),
    ] {
        assert!(tree_drop_target(0, y, height, count).is_none());
    }
}
