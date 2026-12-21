

/// A shaped clip is a node like any other: the box states it, the batch names
/// it, and the scissor falls back to the rectangle the shape fits inside.
#[test]
fn a_clip_path_states_its_shape_in_the_tree() {
    let (world, _) = clip_path_canvas("circle(50px at 50px 50px)");
    let draw_list = world.resource::<UIDrawList>();
    let batch = &draw_list.batches[0];

    assert_eq!(
        draw_list.clips.shape(batch.clip),
        &acacia_ui_paint::ClipShape::Ellipse {
            center: [50.0, 50.0],
            radii: [50.0, 50.0],
        },
        "a circle is an ellipse whose radii agree"
    );
    assert!(
        !draw_list.clips.is_rectangular(batch.clip),
        "a circle is not a scissor, so the batch needs coverage as well"
    );
    assert_eq!(
        draw_list.scissor(batch),
        Some([0, 0, 100, 100]),
        "the scissor is the box the shape fits inside, never tighter"
    );
}

/// An inset with square corners is a rectangle however it was written, so it
/// keeps the hardware scissor rather than asking for a mask it does not need.
#[test]
fn an_inset_with_square_corners_stays_a_scissor() {
    let (world, _) = clip_path_canvas("inset(10px)");
    let draw_list = world.resource::<UIDrawList>();
    let batch = &draw_list.batches[0];

    assert_eq!(
        draw_list.clips.shape(batch.clip),
        &acacia_ui_paint::ClipShape::Rect([10.0, 10.0, 80.0, 80.0])
    );
    assert!(draw_list.clips.is_rectangular(batch.clip));
    assert_eq!(draw_list.scissor(batch), Some([10, 10, 80, 80]));
}

/// Rounding the corners of the same inset keeps the rectangle and cuts its
/// corners, which the scissor alone cannot state.
#[test]
fn rounding_an_inset_asks_for_more_than_a_scissor() {
    let (world, _) = clip_path_canvas("inset(10px round 20px)");
    let draw_list = world.resource::<UIDrawList>();
    let batch = &draw_list.batches[0];

    assert_eq!(
        draw_list.clips.shape(batch.clip),
        &acacia_ui_paint::ClipShape::RoundedRect {
            rect: [10.0, 10.0, 80.0, 80.0],
            radii: [[20.0; 2]; 4],
        }
    );
    assert!(!draw_list.clips.is_rectangular(batch.clip));
    assert_eq!(
        draw_list.scissor(batch),
        Some([10, 10, 80, 80]),
        "the corners are cut inside the scissor, not by it"
    );
}

#[test]
fn elliptical_inset_radii_resolve_against_each_reference_axis_and_hit_the_same_shape() {
    let (world, entity) = clipped_canvas(concat!(
        "<style>#shape { left: 0; top: 0; width: 200px; height: 100px;",
        " clip-path: inset(10px round 25% / 20%); background-color: red; }</style>",
        "<div id=\"shape\"></div>"
    ));
    let draw_list = world.resource::<UIDrawList>();
    let clip = draw_list.batches[0].clip;
    assert_eq!(
        draw_list.clips.shape(clip),
        &acacia_ui_paint::ClipShape::RoundedRect {
            rect: [10.0, 10.0, 180.0, 80.0],
            radii: [[50.0, 20.0]; 4],
        }
    );
    let shape = node_index(&world, entity, "#shape");
    let state = canvas(&world, entity);
    for (point, reachable) in [
        ([12.0, 12.0], false),
        ([12.0, 28.0], true),
        ([60.0, 11.0], true),
        ([9.0, 50.0], false),
    ] {
        assert_eq!(
            hit_test_canvas_at(&world, &state, point) == Some(shape),
            reachable,
            "{point:?}"
        );
    }
}

/// The pointer is answered from the shape, so a corner the circle cut away is
/// not reachable even though it is inside the box and inside its scissor.
#[test]
pub(crate) fn the_pointer_stops_at_the_shapes_edge() {
    crate::test_support::the_pointer_stops_at_the_shapes_edge();
}

/// A polygon is read by the rule it names rather than by whatever triangles a
/// renderer would have built, so the two answers cannot drift apart.
#[test]
fn a_polygon_is_hit_by_the_rule_it_names() {
    let (world, entity) = clip_path_canvas("polygon(50% 0%, 100% 100%, 0% 100%)");
    let shape = node_index(&world, entity, "#shape");
    {
        let draw_list = world.resource::<UIDrawList>();
        let batch = &draw_list.batches[0];
        assert_eq!(
            draw_list.clips.shape(batch.clip),
            &acacia_ui_paint::ClipShape::Polygon {
                points: vec![[50.0, 0.0], [100.0, 100.0], [0.0, 100.0]],
                even_odd: false,
            },
            "percentages resolve against the box being clipped"
        );
    }

    let state = canvas(&world, entity);
    assert_eq!(hit_test_canvas_at(&world, &state, [50.0, 60.0]), Some(shape));
    assert_ne!(
        hit_test_canvas_at(&world, &state, [5.0, 5.0]),
        Some(shape),
        "the corner the triangle leaves out is not reachable"
    );
}

/// A clip path cuts what is inside the box as well as the box itself, so a
/// child sitting in a corner the shape removed is neither painted there nor
/// reachable there.
#[test]
fn a_clip_path_cuts_the_boxes_inside_it_too() {
    let (world, entity) = clipped_canvas(concat!(
        "<style>",
        "#shape { left: 0; top: 0; width: 100px; height: 100px;",
        " clip-path: circle(50px at 50px 50px); }",
        "#child { left: 0; top: 0; width: 100px; height: 100px;",
        " background-color: #00ff00; }",
        "</style>",
        "<div id=\"shape\"><div id=\"child\"></div></div>"
    ));
    let child = node_index(&world, entity, "#child");

    {
        let draw_list = world.resource::<UIDrawList>();
        let batch = &draw_list.batches[0];
        assert!(
            !draw_list.clips.is_rectangular(batch.clip),
            "the child paints under the shape its parent stated"
        );
        assert!(matches!(
            draw_list.clips.shape(batch.clip),
            acacia_ui_paint::ClipShape::Ellipse { .. }
        ));
    }

    let state = canvas(&world, entity);
    assert_eq!(hit_test_canvas_at(&world, &state, [50.0, 50.0]), Some(child));
    assert_ne!(
        hit_test_canvas_at(&world, &state, [5.0, 5.0]),
        Some(child),
        "the parent's shape stops the pointer before the child sees it"
    );
}

#[test]
fn overflow_hidden_with_border_radius_and_rotation_emit_stencil_clip_shapes() {
    let (world, _) = clipped_canvas(concat!(
        "<style>",
        "#rounded { position: absolute; left: 0; top: 0; width: 40px; height: 40px;",
        " overflow: hidden; border-radius: 12px; }",
        "#child1 { width: 40px; height: 40px; background-color: #ff0000; }",
        "#rotated { position: absolute; left: 40px; top: 0; width: 40px; height: 40px;",
        " overflow: hidden; transform: rotate(45deg); }",
        "#child2 { width: 40px; height: 40px; background-color: #00ff00; }",
        "</style>",
        "<div id=\"rounded\"><div id=\"child1\"></div></div>",
        "<div id=\"rotated\"><div id=\"child2\"></div></div>"
    ));
    let draw_list = world.resource::<UIDrawList>();
    let rounded_clip = draw_list.batches[0].clip;
    assert_eq!(
        draw_list.clips.shape(rounded_clip),
        &acacia_ui_paint::ClipShape::RoundedRect {
            rect: [0.0, 0.0, 40.0, 40.0],
            radii: [[12.0; 2]; 4],
        }
    );
    assert!(!draw_list.clips.is_rectangular(rounded_clip));

    let rotated_clip = draw_list.batches[1].clip;
    assert!(matches!(
        draw_list.clips.shape(rotated_clip),
        acacia_ui_paint::ClipShape::Transformed { .. }
    ));
    assert!(!draw_list.clips.is_rectangular(rotated_clip));
}

#[test]
fn overflow_hidden_clips_to_rounded_padding_box_in_draw_and_hit_test() {
    let doc = concat!(
        "<style>",
        "html, body { margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }",
        "#clipper { position: absolute; left: 0; top: 0; width: 60px; height: 40px;",
        " border-width: 10px; border-style: solid; border-color: #0000ff;",
        " border-radius: 20px / 14px; overflow: hidden; }",
        "#child { width: 80px; height: 60px; background-color: #ff0000; }",
        "</style>",
        "<div id=\"clipper\"><div id=\"child\"></div></div>",
    );
    let (mut world, entity) = input_canvas(doc, 200, 200);
    ui_paint_system(&mut world);

    let clipper = node_index(&world, entity, "#clipper");
    let child = node_index(&world, entity, "#child");
    let draw_list = world.resource::<UIDrawList>();
    let child_clip = draw_list.batches.last().expect("child batch").clip;
    assert_eq!(
        draw_list.clips.shape(child_clip),
        &acacia_ui_paint::ClipShape::RoundedRect {
            rect: [10.0, 10.0, 60.0, 40.0],
            radii: [[10.0, 4.0]; 4],
        },
        "overflow: hidden must clip to the padding box inset by border width and border radius"
    );

    let state = canvas(&world, entity);
    assert_eq!(hit_test_canvas_at(&world, &state, [40.0, 30.0]), Some(child));
    assert_eq!(
        hit_test_canvas_at(&world, &state, [5.0, 30.0]),
        Some(clipper),
        "border strip sits outside padding-box overflow clip so parent takes the hit"
    );
    assert_eq!(
        hit_test_canvas_at(&world, &state, [11.0, 11.0]),
        Some(clipper),
        "corner clipped by inset [10,4] padding-box radius misses child while staying inside parent [20,14] corner"
    );
    assert_ne!(
        hit_test_canvas_at(&world, &state, [2.0, 2.0]),
        Some(clipper),
        "point outside elliptical [20,14] border-radius must miss box"
    );
}

#[test]
fn hit_test_respects_elliptical_border_radius_and_transformed_clip_path() {
    let doc = concat!(
        "<style>",
        "html, body { margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }",
        "#card { position: absolute; left: 0; top: 0; width: 100px; height: 60px;",
        " border-radius: 30px / 15px; background-color: #ff0000; }",
        "#diamond { position: absolute; left: 10px; top: 80px; width: 80px; height: 80px;",
        " clip-path: polygon(50% 0%, 100% 50%, 50% 100%, 0% 50%);",
        " transform: rotate(30deg) scale(2.0, 1.0); background-color: #00ff00; }",
        "#sheared { position: absolute; left: 120px; top: 20px; width: 60px; height: 60px;",
        " clip-path: polygon(50% 0%, 100% 50%, 50% 100%, 0% 50%);",
        " transform: matrix3d(1, 0, 0, 0, 0.5, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1); background-color: #0000ff; }",
        "</style>",
        "<div id=\"card\"></div><div id=\"diamond\"></div><div id=\"sheared\"></div>",
    );
    let (mut world, entity) = input_canvas(doc, 300, 300);
    ui_paint_system(&mut world);

    let card = node_index(&world, entity, "#card");
    let diamond = node_index(&world, entity, "#diamond");
    let sheared = node_index(&world, entity, "#sheared");
    let state = canvas(&world, entity);

    assert_eq!(hit_test_canvas_at(&world, &state, [50.0, 30.0]), Some(card));
    assert_eq!(
        hit_test_canvas_at(&world, &state, [20.0, 3.0]),
        Some(card),
        "inside elliptical border-radius arc should hit even near horizontal edge"
    );
    assert_ne!(
        hit_test_canvas_at(&world, &state, [3.0, 3.0]),
        Some(card),
        "outside elliptical border-radius with overflow: visible must miss"
    );

    let draw_list = world.resource::<UIDrawList>();
    let diamond_clip = draw_list
        .batches
        .iter()
        .find(|batch| {
            draw_list.clips.contains(batch.clip, [50.0, 120.0]) && !draw_list.clips.contains(batch.clip, [150.0, 50.0])
        })
        .expect("diamond clip batch")
        .clip;
    let sheared_clip = draw_list
        .batches
        .iter()
        .find(|batch| {
            draw_list.clips.contains(batch.clip, [150.0, 50.0]) && !draw_list.clips.contains(batch.clip, [50.0, 120.0])
        })
        .expect("sheared clip batch")
        .clip;
    assert!(matches!(
        draw_list.clips.shape(sheared_clip),
        acacia_ui_paint::ClipShape::Transformed { .. } | acacia_ui_paint::ClipShape::Polygon { .. }
    ));

    for y in (80..=160).step_by(8) {
        for x in (0..=140).step_by(8) {
            let pt = [x as f32 + 0.5, y as f32 + 0.5];
            let hit = hit_test_canvas_at(&world, &state, pt) == Some(diamond);
            let drawn = draw_list.clips.contains(diamond_clip, pt);
            assert_eq!(hit, drawn, "rotated+scaled clip-path hit/draw parity failed at {pt:?}");
        }
    }
    for y in (15..=85).step_by(7) {
        for x in (110..=195).step_by(7) {
            let pt = [x as f32 + 0.5, y as f32 + 0.5];
            let hit = hit_test_canvas_at(&world, &state, pt) == Some(sheared);
            let drawn = draw_list.clips.contains(sheared_clip, pt);
            assert_eq!(hit, drawn, "matrix3d sheared clip-path hit/draw parity failed at {pt:?}");
        }
    }
}
