// A mask is read once for a subtree rather than once for each box in it, which
// is why it isolates one. These pin what the frame records about that: that a
// masked box asks for a layer, that the layer names the image and the channel
// to read, and that the mask covers what the subtree drew rather than the box
// that asked for it.

use acacia_ui_paint::{UiEffect, UiImageSource, UiMaskMode};

/// A masked box with a child hanging below it, so the subtree the mask covers
/// is not the box that carries the mask.
const MASKED_DOC: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }
div { position: absolute; background-color: rgb(255, 0, 0); }
#outer { left: 40px; top: 20px; width: 100px; height: 60px;
         mask-image: url("cutout.png"); }
#child { left: 0; top: 100px; width: 30px; height: 30px; }
</style></head><body>
<div id="outer"><div id="child"></div></div>
</body></html>"#;

/// The mask of the one layer the frame isolated.
fn only_mask(draw_list: &UiDrawList) -> (UiImageSource, UiMaskMode) {
    let mut chains = draw_list.layers.chains();
    let (_, chain) = chains.next().expect("one layer carries an effect");
    assert!(chains.next().is_none(), "and only one does");
    match chain {
        [UiEffect::Mask { source, mode }] => (source.clone(), *mode),
        other => panic!("the layer was isolated for a mask, not for {other:?}"),
    }
}

#[test]
fn an_unmasked_box_is_not_isolated() {
    let doc = MASKED_DOC.replace("mask-image: url(\"cutout.png\");", "");
    let (world, _) = layered_canvas(&doc, &[]);
    let draw_list = world.resource::<UiDrawList>();

    assert!(
        draw_list.layers.is_empty(),
        "isolation costs a surface, so an unmasked box pays for none"
    );
}

/// The subtree's batches are a run, and the layer names the run as well as the
/// image that scales it.
#[test]
fn a_masked_subtree_becomes_a_layer_that_names_the_mask() {
    let (world, entity) = layered_canvas(MASKED_DOC, &[]);
    let draw_list = world.resource::<UiDrawList>();

    assert_eq!(draw_list.layers.len(), 2, "the root and the masked box");
    let layer = draw_list
        .layers
        .resolve_order()
        .next()
        .expect("one layer resolves");

    let span = canvas_span(&world, entity);
    let held = draw_list.layers.batches(layer);
    assert!(
        !held.is_empty() && span.start <= held.start && held.end <= span.end,
        "the layer holds the subtree's own batches: {held:?} of {span:?}"
    );

    let (source, mode) = only_mask(&draw_list);
    assert_eq!(source, UiImageSource::Asset("cutout.png".to_string()));
    assert_eq!(
        mode,
        UiMaskMode::Alpha,
        "`match-source` is answered by what the source is, and every mask this \
         engine can name is a raster image"
    );
}

#[test]
fn a_luminance_mask_is_recorded_as_one() {
    let doc = MASKED_DOC.replace(
        "mask-image: url(\"cutout.png\");",
        "mask-image: url(\"cutout.png\"); mask-mode: luminance;",
    );
    let (world, _) = layered_canvas(&doc, &[]);
    let draw_list = world.resource::<UiDrawList>();

    assert_eq!(only_mask(&draw_list).1, UiMaskMode::Luminance);
}

/// What the mask has to cover is what the subtree drew. The child here hangs
/// well below its parent, so sizing the surface from the masked box alone
/// would cut it off.
#[test]
fn the_mask_covers_the_subtree_rather_than_the_box_that_asked_for_it() {
    let (world, _) = layered_canvas(MASKED_DOC, &[]);
    let draw_list = world.resource::<UiDrawList>();
    let layer = draw_list
        .layers
        .resolve_order()
        .next()
        .expect("one layer resolves");

    // `#outer` covers (40, 20) to (140, 80); `#child` sits at (40, 120) and
    // reaches (70, 150).
    assert_layer_rect(draw_list.layers.content(layer), [40.0, 20.0, 100.0, 130.0]);
    assert_eq!(
        draw_list.layers.reach(layer),
        0.0,
        "a mask reads only what it is handed"
    );
}

/// Two reasons to isolate a subtree are still one subtree. A second layer here
/// would cost a second surface and composite the same boxes twice.
#[test]
fn a_masked_box_the_compositor_is_also_carrying_is_isolated_once() {
    let (world, _) = layered_canvas(MASKED_DOC, &[("#outer", 0.5)]);
    let draw_list = world.resource::<UiDrawList>();

    assert_eq!(draw_list.layers.len(), 2, "the root and the masked box");
    assert_eq!(
        only_mask(&draw_list).0,
        UiImageSource::Asset("cutout.png".to_string()),
    );
}

/// `#outer` masked by a conic gradient opaque for the first quarter turn from
/// `from` and transparent after it: a radial fill a quarter of the way round.
fn quarter_fill_doc(from: &str) -> String {
    MASKED_DOC.replace(
        "mask-image: url(\"cutout.png\");",
        &format!("mask-image: conic-gradient(from {from}, black 25%, transparent 25%);"),
    )
}

/// The quarters of `#outer` the gradient mask the frame recorded leaves
/// visible, read at the middle of each, well away from the stop's edge.
fn filled_quarters(draw_list: &UiDrawList) -> Vec<&'static str> {
    let (source, _) = only_mask(draw_list);
    let UiImageSource::Gradient(image) = source else {
        panic!("a gradient mask is drawn as an image of its own, not {source:?}");
    };
    assert_eq!(image.size(), [100, 60], "one texel for each pixel of the box");
    let texels = image.rasterize();
    let quarters = [
        ("top right", [75, 15]),
        ("bottom right", [75, 45]),
        ("bottom left", [25, 45]),
        ("top left", [25, 15]),
    ];
    quarters
        .into_iter()
        .filter(|(name, [column, row])| {
            let alpha = texels[((row * image.size()[0] + column) * 4 + 3) as usize];
            assert!(alpha == 0 || alpha == 255, "{name} is a hard stop's side: {alpha}");
            alpha == 255
        })
        .map(|(name, _)| name)
        .collect()
}

/// A gradient names no file, so the frame draws it at the size of the box that
/// asked for it and the layer reads that image as it reads any other.
#[test]
fn a_gradient_mask_is_recorded_as_an_image_of_the_box() {
    let (world, _) = layered_canvas(&quarter_fill_doc("0deg"), &[]);
    let draw_list = world.resource::<UiDrawList>();

    assert_eq!(only_mask(&draw_list).1, UiMaskMode::Alpha);
    assert_eq!(filled_quarters(&draw_list), ["top right"]);
}

/// A radial fill driven from a script: each write of the start angle moves the
/// filled sector round with it, the frame after it lands.
#[test]
pub(in crate::systems) fn writing_the_start_angle_turns_the_filled_sector() {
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
