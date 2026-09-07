// `grid-auto-flow`: which axis automatic placement fills first, and whether it
// backfills the holes sparse packing leaves behind.
//
// Every expected box is derived from the CSS placement algorithm by hand. The
// grids here use fixed tracks so a position is only ever a count of tracks:
// what is under test is which cell an item lands in, never how wide a track is.

/// A grid item with no placement of its own, so automatic placement decides
/// both of its axes.
fn auto_placed() -> ComputedStyle {
    ComputedStyle::default()
}

/// A grid item pinned to one axis and left automatic on the other, which is
/// what forces the hole dense packing has to find.
fn at_column(column: i16) -> ComputedStyle {
    ComputedStyle {
        grid_column: GridLine {
            start: Some(column),
            end: None,
        },
        ..Default::default()
    }
}

fn at_row(row: i16) -> ComputedStyle {
    ComputedStyle {
        grid_row: GridLine {
            start: Some(row),
            end: None,
        },
        ..Default::default()
    }
}

/// Three 100px columns with 50px rows created on demand: an item's column is
/// `x / 100` and its row is `y / 50`.
fn row_flow_grid(flow: GridAutoFlow) -> ComputedStyle {
    ComputedStyle {
        display: Display::Grid,
        width: LengthPercentageAuto::Px(300.0),
        grid_template_columns: vec![
            TrackSize::single(TrackBreadth::Px(100.0)),
            TrackSize::single(TrackBreadth::Px(100.0)),
            TrackSize::single(TrackBreadth::Px(100.0)),
        ]
        .into_iter()
        .map(TrackComponent::Single)
        .collect(),
        grid_auto_rows: vec![TrackSize::single(TrackBreadth::Px(50.0))],
        grid_auto_flow: flow,
        ..Default::default()
    }
}

/// Two 50px rows with 100px columns created on demand: the mirror of
/// [`row_flow_grid`] for the flows that fill columns first.
fn column_flow_grid(flow: GridAutoFlow) -> ComputedStyle {
    ComputedStyle {
        display: Display::Grid,
        width: LengthPercentageAuto::Px(200.0),
        height: LengthPercentageAuto::Px(100.0),
        grid_template_rows: vec![
            TrackSize::single(TrackBreadth::Px(50.0)),
            TrackSize::single(TrackBreadth::Px(50.0)),
        ]
        .into_iter()
        .map(TrackComponent::Single)
        .collect(),
        grid_auto_columns: vec![TrackSize::single(TrackBreadth::Px(100.0))],
        grid_auto_flow: flow,
        ..Default::default()
    }
}

#[track_caller]
fn assert_placed_at(layout: &LayoutResult, x: f32, y: f32, what: &str) {
    assert!(
        (layout.x - x).abs() < 0.01 && (layout.y - y).abs() < 0.01,
        "{what} belongs at ({x}, {y}), got ({}, {})",
        layout.x,
        layout.y
    );
}

/// An item that states no placement is placed by the container's flow, filling
/// the flow axis before starting a new track across it.
#[test]
fn automatic_placement_fills_the_axis_the_flow_names() {
    let children = [auto_placed(), auto_placed(), auto_placed(), auto_placed()];

    let (mut tree, nodes) = grid_tree(&row_flow_grid(GridAutoFlow::Row), &children);
    tree.compute(800.0, 600.0);
    assert_placed_at(&tree.layout(nodes[0]), 0.0, 0.0, "row flow item 1");
    assert_placed_at(&tree.layout(nodes[1]), 100.0, 0.0, "row flow item 2");
    assert_placed_at(&tree.layout(nodes[2]), 200.0, 0.0, "row flow item 3");
    // The fourth item does not fit the third column, so the flow creates a row.
    assert_placed_at(&tree.layout(nodes[3]), 0.0, 50.0, "row flow item 4");

    let (mut tree, nodes) = grid_tree(&column_flow_grid(GridAutoFlow::Column), &children);
    tree.compute(800.0, 600.0);
    assert_placed_at(&tree.layout(nodes[0]), 0.0, 0.0, "column flow item 1");
    assert_placed_at(&tree.layout(nodes[1]), 0.0, 50.0, "column flow item 2");
    assert_placed_at(&tree.layout(nodes[2]), 100.0, 0.0, "column flow item 3");
    assert_placed_at(&tree.layout(nodes[3]), 100.0, 50.0, "column flow item 4");
}

/// Sparse packing never moves the cursor backwards, so an item pinned to a late
/// column leaves the cells before it empty and the next item starts a new row.
/// Dense packing restarts the search for every item, so that same next item
/// backfills the hole and ends up in the first cell of the first row.
#[test]
fn dense_row_packing_backfills_the_hole_sparse_packing_leaves() {
    let children = [at_column(3), auto_placed()];

    let (mut tree, nodes) = grid_tree(&row_flow_grid(GridAutoFlow::Row), &children);
    tree.compute(800.0, 600.0);
    assert_placed_at(&tree.layout(nodes[0]), 200.0, 0.0, "the pinned item");
    assert_placed_at(&tree.layout(nodes[1]), 0.0, 50.0, "the item after it");

    let (mut tree, nodes) = grid_tree(&row_flow_grid(GridAutoFlow::RowDense), &children);
    tree.compute(800.0, 600.0);
    assert_placed_at(
        &tree.layout(nodes[0]),
        200.0,
        0.0,
        "a pinned item is placed where it says, whatever the flow packs like",
    );
    assert_placed_at(
        &tree.layout(nodes[1]),
        0.0,
        0.0,
        "the item after it, backfilled into the hole",
    );
}

/// The same difference on the other axis: a column flow packs down a column
/// before starting the next one, and its dense form backfills upwards.
#[test]
fn dense_column_packing_backfills_up_the_column() {
    let children = [at_row(2), auto_placed()];

    let (mut tree, nodes) = grid_tree(&column_flow_grid(GridAutoFlow::Column), &children);
    tree.compute(800.0, 600.0);
    assert_placed_at(&tree.layout(nodes[0]), 0.0, 50.0, "the pinned item");
    assert_placed_at(&tree.layout(nodes[1]), 100.0, 0.0, "the item after it");

    let (mut tree, nodes) = grid_tree(&column_flow_grid(GridAutoFlow::ColumnDense), &children);
    tree.compute(800.0, 600.0);
    assert_placed_at(&tree.layout(nodes[0]), 0.0, 50.0, "the pinned item");
    assert_placed_at(
        &tree.layout(nodes[1]),
        0.0,
        0.0,
        "the item after it, backfilled into the hole",
    );
}
