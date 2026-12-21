/// A radial fill switched from a script via authored CSS classes: each class
/// change moves the filled sector round with it, the frame after it lands.
#[test]
fn writing_the_start_angle_turns_the_filled_sector() {
    let html = quarter_fill_doc("0deg").replace(
        "</style>",
        concat!(
            "#outer.from-180 { mask-image: conic-gradient(from 180deg, black 25%, transparent 25%); }",
            "#outer.from-90 { mask-image: conic-gradient(from 90deg, black 25%, transparent 25%); }",
            "</style>",
        ),
    );
    let (mut world, entity) = layered_canvas(&html, &[]);
    assert_eq!(filled_quarters(&world.resource::<UIDrawList>()), ["top right"]);

    for (class, filled) in [("from-180", "bottom left"), ("from-90", "bottom right")] {
        set_quarter_fill_class(&mut world, entity, class);
        ui_frame_context_system(&mut world);
        ui_style_resolution_system(&mut world);
        ui_layout_system(&mut world);
        ui_text_shaping_system(&mut world);
        ui_paint_system(&mut world);
        assert_eq!(
            filled_quarters(&world.resource::<UIDrawList>()),
            [filled],
            "class {class}"
        );
    }
}

/// Toggle an authored gradient-mask class on `#outer` through the canonical
/// presentation command batch.
fn set_quarter_fill_class(world: &mut World, canvas: acacia_core::Entity, class_name: &str) {
    use acacia_ui_api::{
        UIBool, UICommandId, UICommandTargetClass, UIMessageRootKind, UIMessageWriter, UIPresentationCommand,
        UIPresentationCommandData, UIPresentationCommands,
    };
    let element = world
        .resource::<UIDocumentStore>()
        .get(canvas)
        .expect("the canvas is mounted")
        .element_handle(world, "outer")
        .expect("the document authors `#outer`");
    let mut writer = UIMessageWriter::new(UIMessageRootKind::PresentationCommands);
    let class = writer.push_str(class_name).expect("the class name fits");
    let write = UIPresentationCommand::new(UIPresentationCommandData::TrySetClass(UICommandTargetClass {
        command: UICommandId::new(1),
        element: acacia_events::entity_to_u64(element),
        class,
        enabled: UIBool::from(true),
    }));
    let commands = writer.push_list(&[write]).expect("the command fits");
    let batch = writer
        .finish(&UIPresentationCommands {
            producing_frame: 0,
            commands,
        })
        .expect("the batch finishes");
    let answer = crate::execute_presentation_message(world, &batch, &mut |_| None).expect("the batch decodes");
    let message = acacia_ui_api::UIMessage::parse(&answer).expect("the answer is a message");
    let root: acacia_ui_api::UIDirectResult = message.root().expect("a direct result");
    let result = message.element(root.results, 0).expect("one result");
    assert_eq!(result.error.get(), None, "the class write is taken");
}
