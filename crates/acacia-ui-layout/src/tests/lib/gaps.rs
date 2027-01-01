// `align-content`, `row-gap`, and `column-gap`: the axis gaps and line
// distribution the canonical Taffy mapping owns.
//
// Every expected position below is the CSS result written out by hand. Nothing
// here re-derives a layout from the same inputs the engine used, so a wrong
// mapping cannot agree with a wrong expectation.

/// A wrapped flex row of four 80x40 items in a 200x200 container: two items per
/// line, because 80 + 20 + 80 fits in 200 and a third would not.
fn wrapped_flex_rows(align_content: AlignContent) -> Vec<Rect> {
    let mut tree = LayoutTree::new();

    let container_style = ComputedStyle {
        display: Display::Flex,
        flex_direction: FlexDirection::Row,
        flex_wrap: FlexWrap::Wrap,
        align_content,
        column_gap: LengthPercentage::Px(20.0),
        row_gap: LengthPercentage::Px(20.0),
        width: LengthPercentageAuto::Px(200.0),
        height: LengthPercentageAuto::Px(200.0),
        ..Default::default()
    };
    let container = tree.add_test_node(computed_to_taffy(&container_style), 0);

    let item_style = ComputedStyle {
        display: Display::Block,
        width: LengthPercentageAuto::Px(80.0),
        height: LengthPercentageAuto::Px(40.0),
        ..Default::default()
    };
    let items: Vec<taffy::NodeId> = (0..4)
        .map(|index| {
            let item = tree.add_test_node(computed_to_taffy(&item_style), index + 1);
            tree.add_child(container, item);
            item
        })
        .collect();

    tree.compute(800.0, 600.0);
    items.into_iter().map(|item| tree.layout(item)).collect()
}

fn assert_at(layout: &Rect, x: f32, y: f32, what: &str) {
    assert!(
        (layout.x() - x).abs() < 0.01 && (layout.y() - y).abs() < 0.01,
        "{what} should be at ({x}, {y}), got ({}, {})",
        layout.x(),
        layout.y()
    );
}

/// `column-gap` separates items inside a flex line and `row-gap` separates the
/// lines, so a wrapped row uses both at once.
#[test]
fn wrapped_flex_lines_use_the_column_gap_across_and_the_row_gap_down() {
    let items = wrapped_flex_rows(AlignContent::FlexStart);

    assert_at(&items[0], 0.0, 0.0, "first item of the first line");
    assert_at(
        &items[1],
        100.0,
        0.0,
        "second item, one 20px column gap over",
    );
    assert_at(&items[2], 0.0, 60.0, "first item of the wrapped line");
    assert_at(&items[3], 100.0, 60.0, "second item of the wrapped line");
}

/// Two 40px lines and one 20px row gap leave 100px of free cross space in a
/// 200px container; `align-content` decides where that free space goes.
#[test]
fn align_content_distributes_the_free_space_between_wrapped_lines() {
    // Packed at the start: the free space is all below.
    assert_at(
        &wrapped_flex_rows(AlignContent::FlexStart)[2],
        0.0,
        60.0,
        "flex-start",
    );
    // Packed at the end: the free space is all above.
    assert_at(
        &wrapped_flex_rows(AlignContent::FlexEnd)[0],
        0.0,
        100.0,
        "flex-end",
    );
    assert_at(
        &wrapped_flex_rows(AlignContent::FlexEnd)[2],
        0.0,
        160.0,
        "flex-end",
    );
    // Centered: half the free space above, half below.
    assert_at(
        &wrapped_flex_rows(AlignContent::Center)[0],
        0.0,
        50.0,
        "center",
    );
    assert_at(
        &wrapped_flex_rows(AlignContent::Center)[2],
        0.0,
        110.0,
        "center",
    );
    // Between: the free space becomes one extra gap between the two lines.
    assert_at(
        &wrapped_flex_rows(AlignContent::SpaceBetween)[0],
        0.0,
        0.0,
        "space-between",
    );
    assert_at(
        &wrapped_flex_rows(AlignContent::SpaceBetween)[2],
        0.0,
        160.0,
        "space-between",
    );
    // Around: half a share before the first line, a full share between them.
    assert_at(
        &wrapped_flex_rows(AlignContent::SpaceAround)[0],
        0.0,
        25.0,
        "space-around",
    );
    assert_at(
        &wrapped_flex_rows(AlignContent::SpaceAround)[2],
        0.0,
        135.0,
        "space-around",
    );
    // Stretch (the initial value) grows both lines to 90px instead of moving
    // them, so the second line starts one row gap after the first.
    assert_at(
        &wrapped_flex_rows(AlignContent::Stretch)[0],
        0.0,
        0.0,
        "stretch",
    );
    assert_at(
        &wrapped_flex_rows(AlignContent::Stretch)[2],
        0.0,
        110.0,
        "stretch",
    );
}

/// A 2x2 grid of 100px columns and 50px rows in a 300x200 container, with a
/// 20px column gap and a 30px row gap.
fn grid_cells(align_content: AlignContent) -> Vec<Rect> {
    let mut tree = LayoutTree::new();

    let container_style = ComputedStyle {
        display: Display::Grid,
        align_content,
        column_gap: LengthPercentage::Px(20.0),
        row_gap: LengthPercentage::Px(30.0),
        width: LengthPercentageAuto::Px(300.0),
        height: LengthPercentageAuto::Px(200.0),
        grid_template_columns: vec![
            TrackSize::single(TrackBreadth::Px(100.0)),
            TrackSize::single(TrackBreadth::Px(100.0)),
        ]
        .into_iter()
        .map(TrackComponent::Single)
        .collect(),
        grid_template_rows: vec![
            TrackSize::single(TrackBreadth::Px(50.0)),
            TrackSize::single(TrackBreadth::Px(50.0)),
        ]
        .into_iter()
        .map(TrackComponent::Single)
        .collect(),
        ..Default::default()
    };
    let container = tree.add_test_node(computed_to_taffy(&container_style), 0);

    let cells = [(1, 1), (1, 2), (2, 1), (2, 2)];
    let placed: Vec<taffy::NodeId> = cells
        .iter()
        .enumerate()
        .map(|(index, &(row, column))| {
            let cell_style = ComputedStyle {
                grid_row: GridLine {
                    start: Some(row),
                    end: Some(row + 1),
                },
                grid_column: GridLine {
                    start: Some(column),
                    end: Some(column + 1),
                },
                ..Default::default()
            };
            let cell = tree.add_test_node(computed_to_taffy(&cell_style), index as u32 + 1);
            tree.add_child(container, cell);
            cell
        })
        .collect();

    tree.compute(800.0, 600.0);
    placed.into_iter().map(|cell| tree.layout(cell)).collect()
}

/// The grid gaps sit between tracks, not around them: two 100px columns with a
/// 20px column gap put the second column at 120, and two 50px rows with a 30px
/// row gap put the second row at 80.
#[test]
fn grid_tracks_are_separated_by_the_axis_gaps() {
    let cells = grid_cells(AlignContent::FlexStart);

    assert_at(&cells[0], 0.0, 0.0, "row 1, column 1");
    assert_at(&cells[1], 120.0, 0.0, "row 1, column 2");
    assert_at(&cells[2], 0.0, 80.0, "row 2, column 1");
    assert_at(&cells[3], 120.0, 80.0, "row 2, column 2");

    assert!(
        (cells[0].width() - 100.0).abs() < 0.01,
        "a cell fills its 100px column, got {}",
        cells[0].width()
    );
}

/// 50 + 30 + 50 of rows in a 200px container leaves 70px of free block space,
/// which `align-content` distributes the same way it does for flex lines.
#[test]
fn align_content_distributes_the_free_space_between_grid_rows() {
    assert_at(&grid_cells(AlignContent::FlexEnd)[0], 0.0, 70.0, "flex-end");
    assert_at(
        &grid_cells(AlignContent::FlexEnd)[2],
        0.0,
        150.0,
        "flex-end",
    );

    assert_at(&grid_cells(AlignContent::Center)[0], 0.0, 35.0, "center");
    assert_at(&grid_cells(AlignContent::Center)[2], 0.0, 115.0, "center");

    assert_at(
        &grid_cells(AlignContent::SpaceBetween)[0],
        0.0,
        0.0,
        "space-between",
    );
    assert_at(
        &grid_cells(AlignContent::SpaceBetween)[2],
        0.0,
        150.0,
        "space-between",
    );
}

/// The gap the layout engine uses comes from exactly two computed longhands,
/// one per axis. Nothing else in the mapping writes it, and there is no second
/// place a gap can enter layout: `computed_to_taffy` is the only producer of a
/// `taffy::Style`, and this is the only assignment to its `gap` field.
#[test]
fn the_two_axis_longhands_are_the_only_source_of_a_layout_gap() {
    let initial = computed_to_taffy(&ComputedStyle::default());
    assert_eq!(initial.gap, taffy::Size::zero(), "the initial gap is zero");

    let gapped = computed_to_taffy(&ComputedStyle {
        column_gap: LengthPercentage::Px(7.0),
        row_gap: LengthPercentage::Percent(25.0),
        ..Default::default()
    });
    assert_eq!(
        gapped.gap.width,
        taffy::LengthPercentage::length(7.0),
        "column-gap is the inline gap"
    );
    assert_eq!(
        gapped.gap.height,
        taffy::LengthPercentage::percent(0.25),
        "row-gap is the block gap"
    );

    // Every other layout longhand leaves the gap alone.
    let unrelated = computed_to_taffy(&ComputedStyle {
        display: Display::Grid,
        flex_wrap: FlexWrap::Wrap,
        align_content: AlignContent::SpaceBetween,
        padding: Sides::all(LengthPercentage::Px(12.0)),
        border_width: Sides::all(LengthPercentage::Px(3.0)),
        margin: Sides::all(LengthPercentageAuto::Px(9.0)),
        width: LengthPercentageAuto::Px(64.0),
        grid_template_columns: vec![TrackSize::single(TrackBreadth::Fr(1.0))]
            .into_iter()
            .map(TrackComponent::Single)
            .collect(),
        ..Default::default()
    });
    assert_eq!(
        unrelated.gap,
        taffy::Size::zero(),
        "no other longhand may write a layout gap"
    );
}
