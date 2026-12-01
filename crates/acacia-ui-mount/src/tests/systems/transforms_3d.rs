

/// `rotateY(60deg)` swings the card's left edge 43.3 px towards an eye 300 px
/// away, which draws that edge 1 / (1 - 43.3 / 300) = 1.169 times larger: at
/// x = 170.8, from y = 120.8 to 179.2. The right edge swings away and is drawn
/// smaller, at x = 221.9.
#[test]
pub(super) fn a_tilted_box_is_pointed_at_where_its_near_edge_is_drawn() {
    crate::test_support::systems::a_tilted_box_is_pointed_at_where_its_near_edge_is_drawn();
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
pub(super) fn a_box_turned_away_with_its_back_hidden_is_not_pointed_at() {
    crate::test_support::systems::a_box_turned_away_with_its_back_hidden_is_not_pointed_at();
}

#[test]
fn perspective_origin_shifts_the_projected_near_edge() {
    crate::test_support::systems::perspective_origin_shifts_the_projected_near_edge();
}
