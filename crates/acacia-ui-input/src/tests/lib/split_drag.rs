// A split view's separator is a handle along the whole of its length: a press
// anywhere on it takes hold, and the drag that follows moves it by as much as
// the pointer moved.

use super::*;

const PAGE: &str = concat!(
    r#"<html><head><style>
html, body { width: 100%; height: 100%; margin: 0; padding: 0; }
acacia-split-view { width: 200px; height: 80px; }
#first { min-width: 60px; max-width: 120px; }
#second { min-width: 80px; }
</style></head><body><acacia-split-view id="split" value="0.5">"#,
    r#"<div id="first"></div><div id="second"></div></acacia-split-view></body></html>"#,
);

fn first_width(world: &World, entity: acacia_core::Entity) -> f32 {
    canvas(world, entity)
        .layout_rect(node_index(world, entity, "#first"))
        .expect("the first pane is laid out")
        .width
}

#[test]
fn a_press_anywhere_along_the_separator_drags_it() {
    for y in [10.0, 40.0, 70.0] {
        let (mut world, entity) = navigation_world(PAGE);
        assert_eq!(first_width(&world, entity), 97.0);
        let x = 97.0 + controls::split::THICKNESS / 2.0;

        report_pointer(&mut world, PRIMARY_WINDOW_ID, [x, y], &["LeftButton"]);
        report_pointer(&mut world, PRIMARY_WINDOW_ID, [x + 10.0, y], &["LeftButton"]);
        report_pointer(&mut world, PRIMARY_WINDOW_ID, [x + 10.0, y], &[]);
        settle_documents(&mut world);

        let width = first_width(&world, entity);
        assert!(
            (width - 107.0).abs() < 0.01,
            "a press {y} pixels down the separator drags it 10 pixels, to {width}"
        );
    }
}
