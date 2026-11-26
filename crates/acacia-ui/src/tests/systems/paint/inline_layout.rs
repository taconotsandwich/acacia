#[test]
fn mixed_text_and_inline_element_share_source_order() {
    let html = r#"
        <style>
            html, body { display: flex; width: 100%; height: 100%; margin: 0; }
            body { flex-direction: column; }
            #mixed {
                display: flex;
                width: 500px;
                font-size: 20px;
                line-height: 24px;
                color: #ff0000;
            }
            #middle { color: #00ff00; font-weight: 700; }
        </style>
        <div id="mixed">before<span id="middle">middle</span>after</div>
    "#;
    let (mut world, entity) = input_canvas(html, 640, 160);
    let mixed = node_index(&world, entity, "#mixed");
    let middle = node_index(&world, entity, "#middle");

    {
        let store = world.resource::<UiDocumentStore>();
        let state = store.get(entity).unwrap();
        let children = &state.dom().node(mixed).children;
        assert_eq!(children.len(), 3);
        let before = children[0];
        let after = children[2];
        let middle_text = state.dom().node(middle).children[0];
        assert!(state.dom().node(before).is_text());
        assert!(state.dom().node(after).is_text());

        let before_rect = state.layout_rect(before).unwrap();
        let middle_rect = state.layout_rect(middle_text).unwrap();
        let after_rect = state.layout_rect(after).unwrap();
        assert_close(before_rect.y, middle_rect.y, "before/middle line");
        assert_close(middle_rect.y, after_rect.y, "middle/after line");
        assert!(before_rect.x + before_rect.width <= middle_rect.x + 0.5);
        assert!(middle_rect.x + middle_rect.width <= after_rect.x + 0.5);

        assert_eq!(
            state.nodes[middle_text as usize].computed_style.font_weight,
            700
        );
        let middle_shape = state.shaped_text.get(&middle_text).unwrap();
        assert_eq!(middle_shape.lines.len(), 1);
        assert_close(middle_shape.width, middle_rect.width, "middle shape width");
    }

    ui_paint_system(&mut world);
    let draw_list = world.resource::<UiDrawList>();
    assert!(draw_list
        .text_instances
        .iter()
        .any(|glyph| glyph.color[0] > 0.9 && glyph.color[1] < 0.1));
    assert!(draw_list
        .text_instances
        .iter()
        .any(|glyph| glyph.color[0] < 0.1 && glyph.color[1] > 0.9));
}
