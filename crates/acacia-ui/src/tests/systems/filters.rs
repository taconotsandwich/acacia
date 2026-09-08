// A filter reads a drawn subtree and writes one, so it isolates the subtree
// the way a mask does -- and then asks for more room than the subtree covers,
// because a blur spreads ink outside every box that laid it down. These pin
// what the frame records about that: that a filtered box asks for a layer,
// that the layer carries the operations in the order they were written, that
// the surface grows by what the blur reads, and how a filter and a mask on one
// box nest.

// `UiLayerEffect` is already in scope: every systems test is included into one
// module, so what one of them imports the rest of them read.
use acacia_ui_paint::UiFilterOp;

/// A filtered box with a child hanging below it, so the subtree the filter
/// reads is not the box that carries the filter.
const FILTERED_DOC: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }
div { position: absolute; background-color: rgb(255, 0, 0); }
#outer { left: 40px; top: 20px; width: 100px; height: 60px;
         filter: blur(4px) saturate(150%); }
#child { left: 0; top: 100px; width: 30px; height: 30px; }
</style></head><body>
<div id="outer"><div id="child"></div></div>
</body></html>"#;

/// The operations of the one layer the frame isolated.
fn only_filter(draw_list: &UiDrawList) -> Vec<UiFilterOp> {
    let mut effects = draw_list.layers.effects();
    let (_, effect) = effects.next().expect("one layer carries an effect");
    assert!(effects.next().is_none(), "and only one does");
    match effect {
        UiLayerEffect::Filter(ops) => ops.clone(),
        other => panic!("the layer was isolated for a filter, not for {other:?}"),
    }
}

#[test]
fn an_unfiltered_box_is_not_isolated() {
    let doc = FILTERED_DOC.replace("filter: blur(4px) saturate(150%);", "");
    let (world, _) = layered_canvas(&doc, &[]);
    let draw_list = world.resource::<UiDrawList>();

    assert!(
        draw_list.layers.is_empty(),
        "isolation costs a surface, so an unfiltered box pays for none"
    );
}

/// The subtree's batches are a run, and the layer names the run as well as the
/// operations it is put through.
#[test]
fn a_filtered_subtree_becomes_a_layer_that_names_its_operations() {
    let (world, entity) = layered_canvas(FILTERED_DOC, &[]);
    let draw_list = world.resource::<UiDrawList>();

    assert_eq!(draw_list.layers.len(), 2, "the root and the filtered box");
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

    // Order is what makes this a list: saturating a blur is not blurring a
    // saturation, and the frame records the order the author wrote.
    assert_eq!(
        only_filter(&draw_list),
        vec![UiFilterOp::Blur(4.0), UiFilterOp::Saturate(1.5)]
    );
}

/// The one geometric fact a filter carries. A blurred subtree spreads ink
/// outside every box in it, so the surface has to hold more than the boxes do
/// -- and the boxes themselves keep the room and the places layout gave them.
#[test]
fn a_blurred_subtree_asks_for_more_room_than_it_covers() {
    let (world, _) = layered_canvas(FILTERED_DOC, &[]);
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
        12.0,
        "a Gaussian is spent by three standard deviations"
    );
    assert_layer_rect(draw_list.layers.bounds(layer), [28.0, 8.0, 124.0, 154.0]);
}

/// Only a blur reads outside the boxes, so a subtree that is merely recoloured
/// needs no more surface than it covers.
#[test]
fn a_subtree_that_is_only_recoloured_asks_for_no_more_room() {
    let doc = FILTERED_DOC.replace(
        "filter: blur(4px) saturate(150%);",
        "filter: grayscale(1) brightness(120%);",
    );
    let (world, _) = layered_canvas(&doc, &[]);
    let draw_list = world.resource::<UiDrawList>();
    let layer = draw_list
        .layers
        .resolve_order()
        .next()
        .expect("one layer resolves");

    assert_eq!(draw_list.layers.reach(layer), 0.0);
    assert_layer_rect(draw_list.layers.bounds(layer), [40.0, 20.0, 100.0, 130.0]);
    assert_eq!(
        only_filter(&draw_list),
        vec![UiFilterOp::Grayscale(1.0), UiFilterOp::Brightness(1.2)]
    );
}

/// A filter and a mask on one box are two passes, not one, and CSS says which
/// order: the filter reads what the box drew, and the mask reads what the
/// filter produced. The filter is therefore the inner layer, resolved first.
#[test]
fn a_box_that_is_both_filtered_and_masked_nests_the_filter_inside_the_mask() {
    let doc = FILTERED_DOC.replace(
        "filter: blur(4px) saturate(150%);",
        "filter: blur(4px); mask-image: url(\"cutout.png\");",
    );
    let (world, _) = layered_canvas(&doc, &[]);
    let draw_list = world.resource::<UiDrawList>();

    assert_eq!(
        draw_list.layers.len(),
        3,
        "the root, the masked layer and the filtered layer inside it"
    );
    let resolved: Vec<&UiLayerEffect> = draw_list
        .layers
        .resolve_order()
        .map(|layer| draw_list.layers.effect(layer))
        .collect();
    assert!(
        matches!(
            resolved.as_slice(),
            [UiLayerEffect::Filter(_), UiLayerEffect::Mask { .. }]
        ),
        "the filter resolves before the mask that reads it: {resolved:?}"
    );
}

/// Two reasons to isolate a subtree are still one subtree: promotion asks for
/// the isolation a filter has already paid for.
#[test]
fn a_filtered_box_the_compositor_is_also_carrying_is_isolated_once() {
    let (world, _) = layered_canvas(FILTERED_DOC, &[("#outer", 0.5)]);
    let draw_list = world.resource::<UiDrawList>();

    assert_eq!(draw_list.layers.len(), 2, "the root and the filtered box");
    assert_eq!(
        only_filter(&draw_list),
        vec![UiFilterOp::Blur(4.0), UiFilterOp::Saturate(1.5)]
    );
}

#[test]
fn an_authored_backdrop_is_a_clipped_empty_step_before_its_own_content() {
    let doc = FILTERED_DOC.replace(
        "filter: blur(4px) saturate(150%);",
        "backdrop-filter: blur(4px) brightness(50%); border-radius: 8px;",
    );
    let (world, entity) = layered_canvas(&doc, &[]);
    let list = world.resource::<UiDrawList>();
    let (layer, effect) = list.layers.effects().next().expect("backdrop layer");
    assert_eq!(
        effect,
        &UiLayerEffect::Backdrop {
            filters: vec![UiFilterOp::Blur(4.0), UiFilterOp::Brightness(0.5)],
            opacity: 1.0
        }
    );
    assert!(list.layers.batches(layer).is_empty());
    assert_eq!(
        list.layers.canvas(layer),
        Some(acacia_ui_paint::UiDrawEntryId {
            entity,
            view_index: 0,
        })
    );
    assert_layer_rect(list.layers.content(layer), [40.0, 20.0, 100.0, 60.0]);
    let clip = list.layers.boundary_clip(layer);
    assert!(!list.clips.contains(clip, [41.0, 21.0]));
    assert!(list.clips.contains(clip, [90.0, 50.0]));
    assert!(!list.clips.contains(clip, [50.0, 130.0]));
}

#[test]
fn a_backdrop_does_not_require_its_box_to_emit_geometry() {
    let doc = r#"<html><head><style>
        html, body { margin: 0; width: 100%; height: 100%; }
        div { width: 80px; height: 60px; backdrop-filter: contrast(0); }
        </style></head><body><div></div></body></html>"#;
    let (world, _) = layered_canvas(doc, &[]);
    let list = world.resource::<UiDrawList>();
    assert!(list.batches.is_empty());
    let (layer, _) = list.layers.effects().next().unwrap();
    assert_layer_rect(list.layers.content(layer), [0.0, 0.0, 80.0, 60.0]);
}

#[test]
fn a_fully_transparent_box_does_not_paint_a_backdrop() {
    let doc = FILTERED_DOC.replace(
        "filter: blur(4px) saturate(150%);",
        "backdrop-filter: contrast(0); opacity: 0;",
    );
    let (world, _) = layered_canvas(&doc, &[]);
    assert!(world
        .resource::<UiDrawList>()
        .layers
        .effects()
        .next()
        .is_none());
}
