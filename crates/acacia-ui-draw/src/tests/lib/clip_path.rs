

/// A shaped clip is a node like any other: the box states it, the batch names
/// it, and the scissor falls back to the rectangle the shape fits inside.
#[test]
fn a_clip_path_states_its_shape_in_the_tree() {
    let (world, _) = clip_path_canvas("circle(50px at 50px 50px)");
    let draw_list = world.resource::<UiDrawList>();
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
    let draw_list = world.resource::<UiDrawList>();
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
    let draw_list = world.resource::<UiDrawList>();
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
    let draw_list = world.resource::<UiDrawList>();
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
            hit_test_canvas_at(&state, point) == Some(shape),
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
        let draw_list = world.resource::<UiDrawList>();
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
    assert_eq!(hit_test_canvas_at(&state, [50.0, 60.0]), Some(shape));
    assert_ne!(
        hit_test_canvas_at(&state, [5.0, 5.0]),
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
        let draw_list = world.resource::<UiDrawList>();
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
    assert_eq!(hit_test_canvas_at(&state, [50.0, 50.0]), Some(child));
    assert_ne!(
        hit_test_canvas_at(&state, [5.0, 5.0]),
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
    let draw_list = world.resource::<UiDrawList>();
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
