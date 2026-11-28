use super::*;

#[test]
pub(in crate::systems) fn authored_path_repaints_after_attribute_changes_and_keeps_canvas_state() {
    let doc = r#"<html><head><style>
html, body { margin: 0; width: 100%; height: 100%; }
#clip { width: 100px; height: 80px; overflow: hidden; }
vector-path { display: block; width: 150px; height: 100px; color: red;
    opacity: 0.5; transform: translate(3px, 4px); }
</style></head><body><div id="clip"><vector-path id="wire"
d="M 10 20 C 40 20 60 60 90 60" stroke-width="2" data-bind-path="wire-data" data-bind-stroke-width="wire-width"></vector-path></div></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    ui_paint_system(&mut world);
    {
        let list = world.resource::<UiDrawList>();
        let batch = list
            .batches
            .iter()
            .find(|b| b.kind == BatchKind::Path)
            .unwrap();
        assert_ne!(batch.clip, acacia_ui_paint::ClipId::ROOT);
        assert!(batch.transform.is_some());
        assert!(
            list.path_vertices
                .iter()
                .all(|v| v.color == [1.0, 0.0, 0.0, 0.5])
        );
        assert!(list.path_vertices.iter().any(|v| v.center == [90.0, 60.0]));
    }
    {
        let store = world.resource_mut::<UiDocumentStore>();
        let state = store.get_mut(entity).unwrap();
        assert!(
            acacia_ui_mount::set_presentation_binding(
                state,
                acacia_ui_api::UiBindingId::from_name("wire-data"),
                acacia_ui_mount::UiBindingValue::Text("M 10 20 L 70 20".into())
            )
            .is_ok()
        );
        assert!(
            acacia_ui_mount::set_presentation_binding(
                state,
                acacia_ui_api::UiBindingId::from_name("wire-width"),
                acacia_ui_mount::UiBindingValue::Number(4.0)
            )
            .is_ok()
        );
    }
    ui_paint_system(&mut world);
    let list = world.resource::<UiDrawList>();
    assert!(list.path_vertices.iter().all(|v| v.radius == 2.0));
    assert!(list.path_vertices.iter().any(|v| v.center == [70.0, 20.0]));
    assert!(list.path_vertices.iter().all(|v| v.center != [90.0, 60.0]));
}

/// `fill` paints the inside of the path by `fill-rule`, and the stroke is
/// drawn after it so it lies on top; a path with no fill is a stroke alone.
#[test]
pub(in crate::systems) fn a_filled_path_paints_its_inside_under_its_stroke() {
    let doc = r#"<html><head><style>
html, body { margin: 0; width: 100%; height: 100%; }
vector-path { display: block; width: 100px; height: 100px; color: red;
    fill: lime; fill-rule: evenodd; }
#bare { fill: transparent; }
</style></head><body><vector-path id="ring"
d="M 0 0 H 60 V 60 H 0 Z M 20 20 H 40 V 40 H 20 Z" stroke-width="2"></vector-path><vector-path id="bare"
d="M 0 0 H 60 V 60 H 0 Z" stroke-width="2"></vector-path></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 300);
    ui_paint_system(&mut world);
    let store = world.resource::<UiDocumentStore>();
    let state = store.get(entity).unwrap();
    let ring = state.dom().query_selector("#ring").unwrap();
    assert_eq!(
        state.style(ring).fill_rule,
        acacia_ui_style::FillRule::EvenOdd
    );
    let list = world.resource::<UiDrawList>();
    let lime = [0.0, 1.0, 0.0, 1.0];
    let red = [1.0, 0.0, 0.0, 1.0];
    let colors: Vec<[f32; 4]> = list.path_vertices.iter().map(|v| v.color).collect();
    let first_red = colors.iter().position(|color| *color == red).unwrap();
    assert!(first_red > 0, "the ring's fill comes first");
    assert!(colors[..first_red].iter().all(|color| *color == lime));
    assert!(
        colors[first_red..].iter().all(|color| *color == red),
        "the ring's stroke follows its fill, and the bare path is a stroke alone"
    );
}
