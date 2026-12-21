#[test]
fn bindings_and_lookup_are_scoped_to_the_requested_document_instance() {
    let (mut world, first) = world(BOUND);
    let second = add_canvas(&mut world, BOUND, 1);
    let instance = collection_instance(&world, second);
    let (write, lookup) = queue(&mut world, |commands| {
        let value = commands.text_value("only second");
        (
            commands.set_binding(instance, UIBindingId::from_name("score"), value),
            commands.find_element(instance, "score"),
        )
    });
    frame(&mut world);
    served(&world, write);
    assert_eq!(
        served(&world, lookup),
        UICommandResultValueData::Element(entity_to_u64(element(&world, second, "score")))
    );
    let store = world.resource::<UIDocumentStore>();
    assert_eq!(
        acacia_ui_mount::presentation_text(&world, store.get(first).unwrap(), element(&world, first, "score"))
            .unwrap(),
        "0"
    );
    assert_eq!(
        acacia_ui_mount::presentation_text(&world, store.get(second).unwrap(), element(&world, second, "score"))
            .unwrap(),
        "only second"
    );
}

#[test]
fn script_class_switch_and_compound_control_payload_live_in_the_command_queue_arena() {
    let (mut world, canvas) = world(concat!(
        r#"<!DOCTYPE html>
<html><head><style>.rotated { transform: rotate(0.5rad); } .kw { color: #00ff00; }</style></head>"#,
        r#"<body><div id="panel"></div><input id="field" type="text" value="let x"></input></body></html>"#,
    ));
    let panel = element(&world, canvas, "panel");
    let field = element(&world, canvas, "field");
    let (classed, ranged) = queue(&mut world, |commands| {
        commands.text_value("preceding unrelated bytes");
        (
            commands.set_class(panel, "rotated", true),
            commands.set_text_ranges(field, &[(0..3, "kw")]),
        )
    });
    frame(&mut world);
    served(&world, classed);
    served(&world, ranged);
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
    use acacia_ui_paint::{
        UIDrawList, UIOverlayDrawList, UIScreenCameraDrawList, UIWorldSpaceDrawList,
    };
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
    let instance = collection_instance(&world, canvas);
    let pick = element(&world, canvas, "pick");
    let replaced = queue(&mut world, |commands| {
        let record = wire_record(commands, 7, "visible option");
        commands.replace_collection(
            instance,
            acacia_ui_api::UICollectionId::from_name("choices"),
            &[record],
        )
    });
    frame(&mut world);
    served(&world, replaced);
    acacia_ui_draw::ui_paint_system(&mut world);
    let closed = world.resource::<UIDrawList>().rect_instances.len();
    let opened = queue(&mut world, |commands| commands.open_popup(pick, None));
    frame(&mut world);
    served(&world, opened);
    acacia_ui_draw::ui_paint_system(&mut world);
    assert!(
        world.resource::<UIDrawList>().rect_instances.len() > closed,
        "the open projected option contributes its background"
    );
}
