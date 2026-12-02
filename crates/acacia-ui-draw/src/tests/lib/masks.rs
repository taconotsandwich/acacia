// A mask is read once for a subtree rather than once for each box in it, which
// is why it isolates one. These pin what the frame records about that: that a
// masked box asks for a layer, that the layer names the image and the channel
// to read, and that the mask covers what the subtree drew rather than the box
// that asked for it.

use acacia_ui_paint::{UiEffect, UiImageSource, UiMaskMode, UiMaskSource};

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
    assert_eq!(source, UiMaskSource::Image(UiImageSource::Asset("cutout.png".to_string())));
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
        UiMaskSource::Image(UiImageSource::Asset("cutout.png".to_string())),
    );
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
