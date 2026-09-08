use super::*;

#[test]
fn authored_colors_stay_encoded_in_styles_and_decode_for_every_painted_primitive() {
    let (mut world, entity) = input_canvas(
        r#"
        <style>
        html, body { margin: 0; width: 100%; height: 100%; }
        #swatch { width: 180px; height: 40px; color: #80808080;
            background-color: #80808080; border-width: 2px; border-color: #80808080;
            outline: 2px solid #80808080; box-shadow: 0px 0px 4px #80808080;
            font-size: 16px; text-decoration: underline; }
        </style><div id="swatch">Color coverage</div>"#,
        320,
        160,
    );
    ui_paint_system(&mut world);
    let node = node_index(&world, entity, "#swatch");
    let authored = world
        .resource::<UiDocumentStore>()
        .get(entity)
        .unwrap()
        .view()
        .style(node)
        .color;
    assert_eq!(authored.r, 128.0 / 255.0);
    assert_eq!(authored.a, 128.0 / 255.0);
    let list = world.resource::<UiDrawList>();
    assert!(
        list.rect_instances.len() >= 4,
        "fill, border, outline and underline"
    );
    assert!(!list.text_instances.is_empty(), "glyphs must paint");
    assert!(!list.shadow_instances.is_empty(), "shadow must paint");
    for color in list
        .rect_instances
        .iter()
        .map(|v| v.color)
        .chain(list.text_instances.iter().map(|v| v.color))
        .chain(list.shadow_instances.iter().map(|v| v.color))
    {
        for channel in &color[..3] {
            assert!(
                (*channel - 0.2158605).abs() < 0.000001,
                "linear gray: {color:?}"
            );
        }
        assert!(
            (color[3] - 128.0 / 255.0).abs() < 0.000001,
            "coverage: {color:?}"
        );
    }
}
