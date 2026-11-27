// Clipping is nested, so the frame states each box's clip once, in one tree,
// and a draw batch or a hit test names the node it sits under. What the
// scissor cuts and what the pointer reaches are then the same answer read
// twice.

/// Paint `body` over a canvas that paints nothing of its own.
fn clipped_canvas(body: &str) -> (World, acacia_core::Entity) {
    let html = format!(
        concat!(
            "<style>",
            "html, body {{ margin: 0; padding: 0; width: 100%; height: 100%;",
            " position: relative; }}",
            "{}",
            "</style>",
            "{}"
        ),
        CLIP_RULES, body
    );
    let (mut world, entity) = input_canvas(&html, 200, 200);
    ui_paint_system(&mut world);
    (world, entity)
}

/// Every box below is absolutely placed, so its border box is exactly the
/// rectangle its own clip states.
const CLIP_RULES: &str = concat!(
    "div { position: absolute; }",
    "#outer { left: 0; top: 0; width: 100px; height: 100px;",
    " overflow: hidden; background-color: #0000ff; }",
    "#inner { left: 50px; top: 50px; width: 100px; height: 100px;",
    " overflow: hidden; background-color: #00ff00; }"
);

const NESTED: &str = r#"<div id="outer"><div id="inner"></div></div>"#;

/// A box nests its clip inside whatever already clipped it, and says only its
/// own rectangle: the chain behind it is the tree, and the scissor a batch is
/// drawn with is what the chain comes to.
#[test]
fn a_nested_clip_is_a_child_of_the_one_it_sits_in() {
    let (world, _) = clipped_canvas(NESTED);
    let draw_list = world.resource::<UiDrawList>();
    assert_eq!(
        draw_list.batches.len(),
        2,
        "each box paints its own background under its own clip: {:?}",
        draw_list.batches
    );

    let outer = draw_list.batches[0].clip;
    let inner = draw_list.batches[1].clip;
    assert_eq!(draw_list.clips.parent(inner), outer);
    assert_eq!(draw_list.clips.parent(outer), ClipId::ROOT);
    assert_eq!(
        draw_list.clips.shape(inner),
        &acacia_ui_paint::ClipShape::Rect([50.0, 50.0, 100.0, 100.0]),
        "the node states the box's own rectangle, not the chain's"
    );

    assert_eq!(
        draw_list.scissor(&draw_list.batches[0]),
        Some([0, 0, 100, 100])
    );
    assert_eq!(
        draw_list.scissor(&draw_list.batches[1]),
        Some([50, 50, 50, 50]),
        "the inner box is cut to the half of itself the outer one lets through"
    );
}

/// Leaving a clip and coming back to it names the node that is already there,
/// so the tree holds one node per clipping box however many batches sit under
/// it.
#[test]
fn returning_to_a_clip_names_the_node_it_already_stated() {
    let (world, _) = clipped_canvas(concat!(
        "<style>",
        "#a { left: 0; top: 0; width: 20px; height: 20px; overflow: hidden;",
        " background-color: #ff0000; }",
        "#b { left: 40px; top: 40px; width: 20px; height: 20px;",
        " background-color: #ffff00; }",
        "</style>",
        "<div id=\"outer\"><div id=\"a\"></div><div id=\"b\"></div></div>"
    ));
    let draw_list = world.resource::<UiDrawList>();

    assert_eq!(
        draw_list.batches.len(),
        3,
        "the outer background, the clipping child, then the plain sibling: {:?}",
        draw_list.batches
    );
    assert_eq!(
        draw_list.batches[0].clip, draw_list.batches[2].clip,
        "the sibling painted after the child is back under the outer clip"
    );
    assert_ne!(draw_list.batches[1].clip, draw_list.batches[0].clip);
    assert_eq!(
        draw_list.clips.len(),
        3,
        "one root and one node per clipping box"
    );
}

/// A document nobody clipped states no clips at all, so every batch is drawn
/// against the whole target with no scissor to set.
#[test]
fn an_unclipped_document_leaves_every_batch_at_the_root() {
    let (world, _) = clipped_canvas(concat!(
        "<style>#plain { left: 10px; top: 10px; width: 40px; height: 20px;",
        " background-color: #ff0000; }</style>",
        "<div id=\"plain\"></div>"
    ));
    let draw_list = world.resource::<UiDrawList>();

    assert!(!draw_list.batches.is_empty(), "the box should paint");
    assert!(
        draw_list.clips.is_empty(),
        "nothing clipped, so the tree holds nothing but its root"
    );
    for batch in &draw_list.batches {
        assert_eq!(batch.clip, ClipId::ROOT);
        assert_eq!(draw_list.scissor(batch), None);
    }
}

/// Hit testing walks the same tree the batches name, so the pointer reaches a
/// box exactly where its scissor lets it paint and nowhere else.
#[test]
fn the_pointer_stops_where_the_scissor_does() {
    let (world, entity) = clipped_canvas(NESTED);
    let inner = node_index(&world, entity, "#inner");
    let scissor = {
        let draw_list = world.resource::<UiDrawList>();
        draw_list
            .scissor(&draw_list.batches[1])
            .expect("the inner box is clipped")
    };

    let state = canvas(&world, entity);
    // Every probe is inside the inner box's own border box, so the only thing
    // that can turn one away is the clip it sits under.
    for point in [
        [60.0, 60.0],
        [95.0, 95.0],
        [120.0, 60.0],
        [60.0, 120.0],
        [140.0, 140.0],
    ] {
        let painted = point[0] > scissor[0] as f32
            && point[0] < (scissor[0] + scissor[2]) as f32
            && point[1] > scissor[1] as f32
            && point[1] < (scissor[1] + scissor[3]) as f32;
        assert_eq!(
            hit_test_canvas_at(&state, point) == Some(inner),
            painted,
            "{point:?} against scissor {scissor:?}"
        );
    }
}

/// However deep the nesting, an axis-aligned rectangle stays a rectangle, so
/// every clip a plain document states is one the hardware scissors rather than
/// a mask it has to draw.
#[test]
fn deep_rectangular_nesting_stays_on_the_scissor_path() {
    let (world, _) = clipped_canvas(concat!(
        "<style>",
        "#a { left: 0; top: 0; width: 120px; height: 120px; overflow: hidden; }",
        "#b { left: 20px; top: 20px; width: 120px; height: 120px; overflow: hidden; }",
        "#c { left: 20px; top: 20px; width: 120px; height: 120px; overflow: hidden;",
        " background-color: #ff0000; }",
        "</style>",
        "<div id=\"a\"><div id=\"b\"><div id=\"c\"></div></div></div>"
    ));
    let draw_list = world.resource::<UiDrawList>();

    assert_eq!(draw_list.clips.len(), 4, "a root and the three boxes");
    let batch = draw_list
        .batches
        .first()
        .expect("the innermost box should paint");

    let mut clip = batch.clip;
    let mut depth = 0;
    while clip != ClipId::ROOT {
        assert!(
            matches!(
                draw_list.clips.shape(clip),
                acacia_ui_paint::ClipShape::Rect(_)
            ),
            "a rectangular clip should stay rectangular"
        );
        assert!(
            draw_list.clips.scissor(clip).is_some(),
            "a rectangular clip is a scissor, not a mask"
        );
        clip = draw_list.clips.parent(clip);
        depth += 1;
    }
    assert_eq!(depth, 3, "the innermost box sits under all three");

    assert_eq!(
        draw_list.clips.shape(batch.clip),
        &acacia_ui_paint::ClipShape::Rect([40.0, 40.0, 120.0, 120.0])
    );
    assert_eq!(
        draw_list.scissor(batch),
        Some([40, 40, 80, 80]),
        "three boxes stepping in by 20 leave what all three share"
    );
}
