// A box tilted out of the plane is drawn into its parent's plane through the
// eye its parent's `perspective` puts in front of it. These tests pin that the
// pointer meets the box where the tilt and the eye draw it: by the ray through
// the pointer rather than by the box's rectangle, never behind the eye, and
// never on a back the author hid.

/// A stage the size of the canvas holding one card at its centre, with a face
/// inside the card. `stage` and `card` are written into those boxes' rules.
///
/// The card is 100 by 50 with its centre at the stage's, `(200, 150)`, which
/// is where both the card turns and the stage's eye looks by default.
fn stage_doc(stage: &str, card: &str) -> String {
    format!(
        r#"<html><head><style>
html, body {{ margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }}
#stage {{ position: absolute; left: 0; top: 0; width: 400px; height: 300px; {stage} }}
#card {{ position: absolute; left: 150px; top: 125px; width: 100px; height: 50px;
        background-color: rgb(0, 0, 255); {card} }}
#face {{ position: absolute; left: 10px; top: 10px; width: 80px; height: 30px; }}
</style></head><body><div id="stage"><div id="card"><div id="face"></div></div></div>
</body></html>"#
    )
}

/// What the pointer hits at each of `points`, as the selector of each.
fn hits_at(world: &World, entity: acacia_core::Entity, points: &[[f32; 2]]) -> Vec<&'static str> {
    let state = canvas(world, entity);
    let name = |node| {
        ["#stage", "#card", "#face"]
            .into_iter()
            .find(|selector| state.dom().query_selector(selector) == Some(node))
            .unwrap_or("other")
    };
    points
        .iter()
        .map(|&point| hit_test_canvas_at(&state, point).map_or("nothing", name))
        .collect()
}

/// `rotateY(60deg)` swings the card's left edge 43.3 px towards an eye 300 px
/// away, which draws that edge 1 / (1 - 43.3 / 300) = 1.169 times larger: at
/// x = 170.8, from y = 120.8 to 179.2. The right edge swings away and is drawn
/// smaller, at x = 221.9.
#[test]
fn a_tilted_box_is_pointed_at_where_its_near_edge_is_drawn() {
    let (world, entity) = input_canvas(
        &stage_doc("perspective: 300px;", "transform: rotateY(60deg);"),
        400,
        300,
    );

    assert_eq!(
        hits_at(&world, entity, &[[172.0, 122.0], [200.0, 150.0], [230.0, 150.0]]),
        ["#card", "#face", "#stage"],
        "above the laid-out top by the near edge, the face at the centre, past the far edge"
    );

    // With no eye the turn only narrows the card, to x = 175..225.
    let (world, entity) = input_canvas(&stage_doc("", "transform: rotateY(60deg);"), 400, 300);
    assert_eq!(
        hits_at(&world, entity, &[[172.0, 122.0], [176.0, 126.0], [230.0, 150.0]]),
        ["#stage", "#card", "#stage"],
    );
}

#[test]
fn a_perspective_alone_moves_nothing() {
    let (world, entity) = input_canvas(&stage_doc("perspective: 100px;", ""), 400, 300);
    let card = node_index(&world, entity, "#card");

    assert_rect(canvas_rect(&world, entity, card), [150.0, 125.0, 100.0, 50.0]);
    assert_eq!(hits_at(&world, entity, &[[151.0, 126.0]]), ["#card"]);
}

#[test]
fn a_box_behind_the_eye_is_neither_bounded_nor_pointed_at() {
    let (world, entity) = input_canvas(
        &stage_doc("perspective: 300px;", "transform: translateZ(400px);"),
        400,
        300,
    );
    let card = node_index(&world, entity, "#card");

    let [_, _, width, height] = canvas_rect(&world, entity, card);
    assert_eq!([width, height], [0.0, 0.0], "nothing of it is in front of the eye");
    assert_eq!(
        hits_at(&world, entity, &[[200.0, 150.0], [160.0, 130.0]]),
        ["#stage", "#stage"],
    );

    // Half way to the eye it is drawn twice the size instead.
    let (world, entity) = input_canvas(
        &stage_doc("perspective: 300px;", "transform: translateZ(150px);"),
        400,
        300,
    );
    let card = node_index(&world, entity, "#card");
    assert_rect(canvas_rect(&world, entity, card), [100.0, 100.0, 200.0, 100.0]);
    assert_eq!(hits_at(&world, entity, &[[110.0, 105.0]]), ["#card"]);
}

#[test]
fn a_box_turned_away_with_its_back_hidden_is_not_pointed_at() {
    let hidden = "backface-visibility: hidden;";
    for (stage, card, expected, what) in [
        ("", "transform: rotateY(180deg);", "#face", "a turned box shows its back"),
        ("", "transform: rotateY(180deg); backface-visibility: hidden;", "#stage", "unless hidden"),
        ("perspective: 300px;", "transform: rotateY(120deg);", "#face", "past a quarter turn"),
        ("perspective: 300px;", "transform: rotateY(120deg); backface-visibility: hidden;", "#stage", "hidden there too"),
        ("perspective: 300px;", "transform: rotateY(60deg); backface-visibility: hidden;", "#face", "a box still facing the eye stays"),
    ] {
        let (world, entity) = input_canvas(&stage_doc(stage, card), 400, 300);
        assert_eq!(hits_at(&world, entity, &[[200.0, 150.0]]), [expected], "{what}");
    }

    // The face is drawn into the card, so it goes with the card's back.
    let (world, entity) = input_canvas(
        &stage_doc("", &format!("transform: rotateY(180deg); {hidden}")),
        400,
        300,
    );
    let face = node_index(&world, entity, "#face");
    let [_, _, width, height] = canvas_rect(&world, entity, face);
    assert_eq!([width, height], [0.0, 0.0], "a hidden back bounds nothing");
}

/// The card's instances stay the rectangle it was laid out as, and its batch
/// carries the projective matrix that foreshortens them: a `w` row of its own,
/// which takes the top-left corner to where the near edge is drawn.
#[test]
fn a_tilted_box_is_drawn_through_a_matrix_with_a_w_row() {
    let (mut world, _entity) = input_canvas(
        &stage_doc("perspective: 300px;", "transform: rotateY(60deg);"),
        400,
        300,
    );
    ui_paint_system(&mut world);

    let list = world.resource::<UiDrawList>();
    let tilted: Vec<_> = list
        .batches
        .iter()
        .filter_map(|batch| batch.transform)
        .collect();
    assert_eq!(tilted.len(), 1, "only the card is tilted: {tilted:?}");
    let matrix = acacia_ui_style::Transform::from_matrix(tilted[0]);
    assert!(matrix.affine().is_none(), "the batch is drawn through perspective");
    let [x, y] = matrix.apply([150.0, 125.0]);
    assert!(
        (x - 170.78).abs() < 1.0e-2 && (y - 120.78).abs() < 1.0e-2,
        "the top-left corner is drawn at the near edge, not at ({x}, {y})"
    );
}
