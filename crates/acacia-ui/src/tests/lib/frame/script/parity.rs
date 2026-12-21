#[test]
fn bindings_and_lookup_are_scoped_to_the_requested_document() {
    let (mut world, first) = world(BOUND);
    let second = add_canvas(&mut world, BOUND, 1);

    let looked_up = {
        let doc = document_from_world(&mut world, second);
        assert_eq!(
            doc.set_binding(UIBindingId::from_name("score"), UIValue::Text("only second".into())),
            Ok(true)
        );
        doc.get_element_by_id("score").unwrap().entity()
    };
    frame(&mut world);

    assert_eq!(looked_up, element(&world, second, "score"));
    assert_eq!(
        document_from_world(&mut world, first)
            .get_element_by_id("score")
            .unwrap()
            .text_content(),
        "0"
    );
    assert_eq!(
        document_from_world(&mut world, second)
            .get_element_by_id("score")
            .unwrap()
            .text_content(),
        "only second"
    );
}

#[test]
fn script_class_switch_and_text_ranges_apply_through_the_document() {
    let (mut world, canvas) = world(concat!(
        r#"<!DOCTYPE html>
<html><head><style>.rotated { transform: rotate(0.5rad); } .kw { color: #00ff00; }</style></head>"#,
        r#"<body><div id="panel"></div><input id="field" type="text" value="let x"></input></body></html>"#,
    ));

    let (panel, field) = {
        let doc = document_from_world(&mut world, canvas);
        let panel = doc.get_element_by_id("panel").unwrap();
        let field = doc.get_element_by_id("field").unwrap();
        assert_eq!(panel.class_list().add("rotated"), Ok(true));
        assert_eq!(field.set_text_ranges(&[UITextRange::new(0, 3, "kw")]), Ok(true));
        (panel.entity(), field.entity())
    };
    frame(&mut world);

    let store = world.resource::<UIDocumentStore>();
    let state = store.get(canvas).unwrap();
    let views = UIWorldViews::new(&world);
    let view = views.tree(state);
    assert_eq!(
        view.style(state.resolve(&world, panel).unwrap()).transform.ops().len(),
        1
    );
    assert_eq!(
        view.control_component(state.resolve(&world, field).unwrap())
            .unwrap()
            .text_ranges
            .len(),
        1
    );
}

#[test]
fn projected_select_popup_paints_projected_option_backgrounds() {
    use acacia_ui_paint::{UIDrawList, UIOverlayDrawList, UIScreenCameraDrawList, UIWorldSpaceDrawList};

    let markup = r#"<!DOCTYPE html><html><head><style>
    select { width: 100px; height: 20px; }
    select > menu:popover-open { display: flex; flex-direction: column; width: 100px; height: 40px; }
    option { width: 100px; height: 20px; background-color: red; }
    </style><template name="choice"><option id="option" acacia-item-key="$key" acacia-bind-text="$item.label"></option></template></head>
    <body><select id="pick" acacia-items="choices" acacia-item-template="choice"></select></body></html>"#;
    let (mut world, canvas) = world(markup);
    world.insert_resource(UIDrawList::new());
    world.insert_resource(UIOverlayDrawList::new());
    world.insert_resource(UIScreenCameraDrawList::new());
    world.insert_resource(UIWorldSpaceDrawList::new());

    assert_eq!(
        document_from_world(&mut world, canvas).replace_collection(
            UICollectionId::from_name("choices"),
            &[collection_record(7, "visible option")],
        ),
        Ok(true)
    );
    frame(&mut world);
    acacia_ui_draw::ui_paint_system(&mut world);
    let closed = world.resource::<UIDrawList>().rect_instances.len();

    assert_eq!(
        document_from_world(&mut world, canvas)
            .get_element_by_id("pick")
            .unwrap()
            .show_popover(),
        Ok(true)
    );
    frame(&mut world);
    acacia_ui_draw::ui_paint_system(&mut world);
    assert!(
        world.resource::<UIDrawList>().rect_instances.len() > closed,
        "the open projected option contributes its background"
    );
}
