use super::*;

#[test]
pub(super) fn authored_path_repaints_after_attribute_changes_and_keeps_canvas_state() {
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
            crate::set_presentation_binding(
                state,
                acacia_ui_api::UiBindingId::from_name("wire-data"),
                crate::UiBindingValue::Text("M 10 20 L 70 20".into())
            )
            .is_ok()
        );
        assert!(
            crate::set_presentation_binding(
                state,
                acacia_ui_api::UiBindingId::from_name("wire-width"),
                crate::UiBindingValue::Number(4.0)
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
