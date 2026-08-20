use super::tests::{canvas, input_canvas, node_index};
use super::*;

#[test]
fn z_index_controls_paint_and_hit_test_order() {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }
#high { position: absolute; left: 0; top: 0; width: 80px; height: 80px; background-color: red; z-index: 10; }
#low { position: absolute; left: 0; top: 0; width: 80px; height: 80px; background-color: blue; z-index: 0; }
</style></head><body><div id="high"></div><div id="low"></div></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    ui_paint_system(&mut world);

    let high = node_index(&world, entity, "#high");
    assert_eq!(
        hit_test_canvas_at(&canvas(&world, entity), [10.0, 10.0]),
        Some(high),
        "the highest z-index sibling should receive the hit"
    );

    let rects = &world.resource::<UiDrawList>().rect_instances;
    let top = rects
        .last()
        .expect("overlapping elements should paint rects");
    assert!(
        top.color[0] > 0.9 && top.color[2] < 0.1,
        "the highest z-index sibling should paint last"
    );
}
