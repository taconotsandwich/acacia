/// A radial fill driven from a script: each write of the start angle moves the
/// filled sector round with it, the frame after it lands.
#[test]
fn writing_the_start_angle_turns_the_filled_sector() {
    let (mut world, entity) = layered_canvas(&quarter_fill_doc("0deg"), &[]);
    assert_eq!(filled_quarters(&world.resource::<UiDrawList>()), ["top right"]);

    for (degrees, filled) in [(180.0_f32, "bottom left"), (90.0, "bottom right")] {
        write_quarter_fill(&world, entity, degrees);
        ui_frame_context_system(&mut world);
        ui_style_resolution_system(&mut world);
        ui_layout_system(&mut world);
        ui_text_shaping_system(&mut world);
        ui_paint_system(&mut world);
        assert_eq!(
            filled_quarters(&world.resource::<UiDrawList>()),
            [filled],
            "from {degrees}deg"
        );
    }
}

/// Write `#outer`'s mask as the quarter fill from `degrees`, the way a managed
/// caller writes a gradient: geometry in the record, stops in the arena.
fn write_quarter_fill(world: &World, canvas: acacia_core::Entity, degrees: f32) {
    use acacia_ui_api::{
        UiAngle, UiCommandId, UiCommandTargetValue, UiGradient, UiGradientConic,
        UiGradientGeometry, UiGradientGeometryData, UiGradientStop, UiLengthPercentage,
        UiMessageRootKind, UiMessageWriter, UiOptionLengthPercentage, UiPosition2,
        UiPresentationCommand, UiPresentationCommandData, UiPresentationCommands,
        UiPropertyValue, UiPropertyValueData,
    };
    let element = world
        .resource::<UiDocumentStore>()
        .get(canvas)
        .expect("the canvas is mounted")
        .element_handle("outer")
        .expect("the document authors `#outer`");
    let property = acacia_ui_style::longhand_id("mask-image").expect("a canonical longhand");
    let quarter = UiOptionLengthPercentage::some(UiLengthPercentage::percent(25.0));
    let mut writer = UiMessageWriter::new(UiMessageRootKind::PresentationCommands);
    let stops = writer
        .push_list(&[
            UiGradientStop {
                color: [0.0, 0.0, 0.0, 1.0],
                position: quarter,
            },
            UiGradientStop {
                color: [0.0, 0.0, 0.0, 0.0],
                position: quarter,
            },
        ])
        .expect("the stops fit");
    let center = UiLengthPercentage::percent(50.0);
    let gradient = UiGradient {
        geometry: UiGradientGeometry::new(UiGradientGeometryData::Conic(UiGradientConic {
            from: UiAngle::radians(degrees.to_radians()),
            position: UiPosition2::new(center, center),
        })),
        stops,
    };
    let write = UiPresentationCommand::new(UiPresentationCommandData::TrySet(
        UiCommandTargetValue {
            command: UiCommandId::new(1),
            element,
            property,
            value: UiPropertyValue::new(UiPropertyValueData::Gradient(gradient)),
        },
    ));
    let commands = writer.push_list(&[write]).expect("the command fits");
    let batch = writer
        .finish(&UiPresentationCommands {
            producing_frame: 0,
            commands,
        })
        .expect("the batch finishes");
    let answer = crate::execute_presentation_message(world, &batch).expect("the batch decodes");
    let message = acacia_ui_api::UiMessage::parse(&answer).expect("the answer is a message");
    let root: acacia_ui_api::UiDirectResult = message.root().expect("a direct result");
    let result = message.element(root.results, 0).expect("one result");
    assert_eq!(result.error.get(), None, "the write is taken");
}
