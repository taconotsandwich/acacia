#[test]
fn a_script_draw_list_reaches_its_element_through_the_document() {
    use acacia_ui_api::{UIDrawKind, UIFillRule};

    let (mut world, canvas) = world(
        r#"<!DOCTYPE html>
<html><body><canvas id="draw"></canvas><div id="box"></div></body></html>"#,
    );
    let path = acacia_ui_mount::UIDrawItem::path(
        "M 0 0 L 10 10",
        Vector2::new(1.0, 2.0),
        acacia_core::Color::new(0.0, 1.0, 0.0, 1.0),
        acacia_core::Color::new(1.0, 0.0, 0.0, 1.0),
        2.0,
        UIFillRule::EvenOdd,
    );

    let draw_entity = {
        let doc = document_from_world(&mut world, canvas);
        let draw = doc.get_element_by_id("draw").unwrap();
        let other = doc.get_element_by_id("box").unwrap();
        assert_eq!(draw.replace_draw_list(std::slice::from_ref(&path)), Ok(true));
        assert_eq!(
            other.replace_draw_list(std::slice::from_ref(&path)),
            Err(UICommandError::WrongValueKind)
        );
        draw.entity()
    };
    frame(&mut world);

    let store = world.resource::<UIDocumentStore>();
    let items = acacia_ui_mount::presentation_draw_list(&world, store.get(canvas).unwrap(), draw_entity).unwrap();
    assert_eq!(
        items,
        [acacia_ui_mount::UIDrawItem {
            kind: UIDrawKind::Path,
            fill_rule: UIFillRule::EvenOdd,
            bounds: Vector4::new(1.0, 2.0, 0.0, 0.0),
            fill: acacia_core::Color::new(0.0, 1.0, 0.0, 1.0),
            stroke: acacia_core::Color::new(1.0, 0.0, 0.0, 1.0),
            stroke_width: 2.0,
            font_size: 0.0,
            data: "M 0 0 L 10 10".into(),
        }]
    );
}
