// An effect that belongs to a subtree rather than to each box in it needs the
// subtree drawn somewhere of its own first. These pin what the frame records
// about that: which batches an isolated subtree holds, where its surface goes
// back, how large the surface has to be, and that a batch crossing the
// boundary keeps the clip, the transform and the image identity it had.

use acacia_ui_paint::{UILayerId, UILayerStep};

/// The batches of the canvas `entity` drew.
fn canvas_span(world: &World, entity: acacia_core::Entity) -> std::ops::Range<usize> {
    let overlay = world.resource::<UIOverlayDrawList>();
    let entry = overlay
        .entries
        .iter()
        .find(|entry| entry.entity == entity)
        .expect("the canvas draws");
    entry.batch_start..entry.batch_start + entry.batch_count
}

/// A box outside the isolated subtree on either side of it, so what the layer
/// holds is a run in the middle of the canvas rather than the whole of it.
const NESTED_DOC: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }
div { position: absolute; background-color: rgb(255, 0, 0); }
#before { left: 0; top: 0; width: 10px; height: 10px; }
#outer { left: 40px; top: 20px; width: 100px; height: 60px; }
#child { left: 0; top: 100px; width: 30px; height: 30px; }
#after { left: 0; top: 0; width: 10px; height: 10px; }
</style></head><body>
<div id="before"></div>
<div id="outer"><div id="child"></div></div>
<div id="after"></div>
</body></html>"#;

#[test]
fn a_frame_that_promoted_nothing_isolates_nothing() {
    let (world, _) = layered_canvas(NESTED_DOC, &[]);
    let draw_list = world.resource::<UIDrawList>();

    assert!(
        draw_list.layers.is_empty(),
        "isolation costs a surface, so nothing gets one for free"
    );
    assert_eq!(draw_list.layers.len(), 1, "the root and nothing else");
}

/// The subtree's batches are a run, and the layer names the run: that is both
/// what it draws and where its surface is composited back.
#[test]
fn a_promoted_subtree_becomes_a_layer_over_the_batches_it_drew() {
    let (world, entity) = layered_canvas(NESTED_DOC, &[("#outer", 0.5)]);
    let draw_list = world.resource::<UIDrawList>();

    assert_eq!(draw_list.layers.len(), 2, "the root and the promoted box");
    let layer = draw_list
        .layers
        .resolve_order()
        .next()
        .expect("one layer resolves");
    assert_eq!(draw_list.layers.parent(layer), Some(UILayerId::ROOT));

    let span = canvas_span(&world, entity);
    let held = draw_list.layers.batches(layer);
    assert!(
        span.start < held.start && held.end < span.end,
        "the layer holds a run inside the canvas, not all of it: {held:?} of {span:?}"
    );

    assert_eq!(
        draw_list.layers.canvas_steps(span.clone()),
        vec![
            UILayerStep::Batches(span.start..held.start),
            UILayerStep::Composite(layer),
            UILayerStep::Batches(held.end..span.end),
        ],
        "the surface is composited exactly where the subtree was painted"
    );
}

/// The surface has to cover what the whole subtree drew, which is not the
/// promoted box: the child here hangs below its parent.
#[test]
fn a_layers_bounds_hold_the_whole_subtree_rather_than_its_root_box() {
    let (world, _) = layered_canvas(NESTED_DOC, &[("#outer", 0.5)]);
    let draw_list = world.resource::<UIDrawList>();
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
        "an opacity reads only what it is handed"
    );
    assert_eq!(draw_list.layers.surface_size(layer), Some((100, 130)));
}

#[test]
fn a_promotion_inside_a_promotion_is_a_layer_inside_a_layer() {
    let (world, _) = layered_canvas(NESTED_DOC, &[("#outer", 0.5), ("#child", 0.25)]);
    let draw_list = world.resource::<UIDrawList>();

    assert_eq!(draw_list.layers.len(), 3);
    let resolved: Vec<_> = draw_list.layers.resolve_order().collect();
    assert_eq!(resolved.len(), 2);
    let (inner, outer) = (resolved[0], resolved[1]);

    assert_eq!(draw_list.layers.parent(inner), Some(outer));
    assert_eq!(draw_list.layers.parent(outer), Some(UILayerId::ROOT));
    assert_eq!(draw_list.layers.depth(inner), 2);

    let held = draw_list.layers.batches(outer);
    let nested = draw_list.layers.batches(inner);
    assert!(
        held.start <= nested.start && nested.end <= held.end,
        "the inner layer's batches are part of what the outer one holds"
    );
    assert_layer_rect(draw_list.layers.content(inner), [40.0, 120.0, 30.0, 30.0]);
}

const CLIPPED_DOC: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }
div { position: absolute; background-color: rgb(255, 0, 0); }
#outer { left: 20px; top: 20px; width: 100px; height: 100px; overflow: hidden; }
#child { left: 10px; top: 10px; width: 40px; height: 40px;
         transform: translate(5px, 7px); }
</style></head><body><div id="outer"><div id="child"></div></div></body></html>"#;

/// Nothing about a batch changes on the way into a layer. Its clip still names
/// a node of the frame's one tree and its transform still names a view slot,
/// which is what carries both across the boundary without a second
/// representation of either.
#[test]
fn a_batch_inside_a_layer_keeps_the_clip_and_the_transform_it_had() {
    let (world, _) = layered_canvas(CLIPPED_DOC, &[("#outer", 0.5)]);
    let draw_list = world.resource::<UIDrawList>();
    let layer = draw_list
        .layers
        .resolve_order()
        .next()
        .expect("one layer resolves");
    let held = draw_list.layers.batches(layer);
    let inside = &draw_list.batches[held.clone()];

    assert_eq!(
        inside.len(),
        2,
        "the box's own background, and the child's, which its transform splits \
         into a batch of its own"
    );

    assert_eq!(inside[0].clip, ClipId::ROOT, "box's own overflow clips children, not itself");
    let clip = inside[1].clip;
    assert_ne!(clip, ClipId::ROOT, "the child paints under the container's clip");
    assert_eq!(
        draw_list.clips.rect(clip),
        Some([20.0, 20.0, 100.0, 100.0]),
        "and it is still the rectangle it stated, in the frame's one tree"
    );

    assert_eq!(inside[0].transform, None);
    assert_eq!(
        inside[1].transform,
        Some(acacia_ui_style::Transform::translation(5.0, 7.0).matrix()),
        "the child is still drawn through its own transform"
    );
    assert!(
        inside[1].view_slot > 0,
        "and still samples the view its transform was interned at"
    );
}

#[test]
fn material_element_isolates_shader_layer_with_opacity_neutral_geometry() {
    let html = r#"<!DOCTYPE html><html><head><style>
        html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
        #box {
            position: absolute;
            left: 12px;
            top: 8px;
            width: 40px;
            height: 24px;
            background-color: rgb(255, 0, 0);
            opacity: 0.5;
            -acacia-material-mix: 0.25;
        }
    </style></head><body><div id="box" style='-acacia-material: url("fx.mat")'></div></body></html>"#;
    let (world, _) = layered_canvas(html, &[]);
    let draw_list = world.resource::<acacia_ui_paint::UIDrawList>();
    let layer = draw_list
        .layers
        .resolve_order()
        .next()
        .expect("material element isolates a shader layer");
    let chain = draw_list.layers.chain(layer);
    assert_eq!(chain.len(), 1);
    let acacia_ui_paint::UIEffect::Shader(spec) = &chain[0] else {
        panic!("expected UIEffect::Shader, got {chain:?}");
    };
    assert_eq!(
        spec.material,
        acacia_ui_paint::UIMaterialRef::Key("fx.mat".to_string())
    );
    assert_eq!(spec.element_rect, [12.0, 8.0, 40.0, 24.0]);
    assert_eq!(spec.opacity, 0.5);
    assert_eq!(spec.properties.len(), 1);
    assert_eq!(spec.properties[0].0, "mix");
    assert_eq!(spec.properties[0].1.as_f64(), Some(0.25));
    let rect = draw_list
        .rect_instances
        .first()
        .expect("coverage background rect emitted");
    assert_eq!(rect.color[3], 1.0, "coverage must stay opacity-neutral");
}
