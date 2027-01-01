// `grid-auto-columns` and `grid-auto-rows`: the sizes a grid gives the tracks
// it creates for items placed outside its template.
//
// Every expected number is derived from the CSS grid model by hand — explicit
// tracks at their template size, implicit ones cycling through the auto list,
// summed in source order — rather than from a second layout pass.

/// A grid container holding one child per style, with the child nodes returned
/// in the order they were added so a test can read any child's box.
fn grid_tree(
    container: &ComputedStyle,
    children: &[ComputedStyle],
) -> (LayoutTree, Vec<taffy::NodeId>) {
    let mut tree = LayoutTree::new();
    let root = tree.add_test_node(computed_to_taffy(container), 0);
    let nodes: Vec<taffy::NodeId> = children
        .iter()
        .enumerate()
        .map(|(index, child)| {
            let node = tree.add_test_node(computed_to_taffy(child), index as u32 + 1);
            tree.add_child(root, node);
            node
        })
        .collect();
    (tree, nodes)
}

/// A box placed in the given one-based column and row, so `at(2, 1)` is the
/// second column of the first row.
fn at(column: i16, row: i16) -> ComputedStyle {
    ComputedStyle {
        display: Display::Block,
        grid_column: GridLine {
            start: Some(column),
            end: Some(column + 1),
        },
        grid_row: GridLine {
            start: Some(row),
            end: Some(row + 1),
        },
        ..Default::default()
    }
}

/// A paragraph 120px long on one line whose longest word is 40px, wrapping into
/// 10px lines at any narrower width. It is the smallest content that makes
/// `min-content` and `max-content` ask for different track sizes.
fn measured_text(available: taffy::Size<taffy::AvailableSpace>) -> taffy::Size<f32> {
    let width = match available.width {
        taffy::AvailableSpace::Definite(width) => width.clamp(40.0, 120.0),
        taffy::AvailableSpace::MinContent => 40.0,
        taffy::AvailableSpace::MaxContent => 120.0,
    };
    taffy::Size {
        width,
        height: (120.0f32 / width).ceil() * 10.0,
    }
}

#[test]
fn an_implicit_track_takes_the_size_its_auto_longhand_states() {
    // The template names one 50px row. The second row exists only because a
    // child was placed there, so `grid-auto-rows` is what decides it, and the
    // explicit row is untouched by that decision.
    let container = ComputedStyle {
        display: Display::Grid,
        width: LengthPercentageAuto::Px(200.0),
        grid_template_columns: vec![TrackSize::single(TrackBreadth::Px(200.0))]
            .into_iter()
            .map(TrackComponent::Single)
            .collect(),
        grid_template_rows: vec![TrackSize::single(TrackBreadth::Px(50.0))]
            .into_iter()
            .map(TrackComponent::Single)
            .collect(),
        grid_auto_rows: vec![TrackSize::single(TrackBreadth::Px(30.0))],
        ..Default::default()
    };
    let (mut tree, nodes) = grid_tree(&container, &[at(1, 1), at(1, 2)]);
    tree.compute(800.0, 600.0);

    let explicit = tree.layout(nodes[0]);
    let implicit = tree.layout(nodes[1]);
    assert!(
        (explicit.height() - 50.0).abs() < 0.01,
        "the template row keeps its 50px, got {}",
        explicit.height()
    );
    assert!(
        (implicit.height() - 30.0).abs() < 0.01,
        "the implicit row takes `grid-auto-rows`, got {}",
        implicit.height()
    );
    assert!(
        (implicit.y() - 50.0).abs() < 0.01,
        "the implicit row starts below the explicit one, got {}",
        implicit.y()
    );
}

#[test]
fn the_implicit_track_list_cycles_over_the_tracks_a_grid_creates() {
    // `10px 30px` across three implicit rows is 10, 30, 10: the list repeats
    // rather than the last entry sticking or the extra row falling back to
    // `auto`. Rows therefore start at 0, 50, 60 and 90.
    let container = ComputedStyle {
        display: Display::Grid,
        width: LengthPercentageAuto::Px(200.0),
        grid_template_columns: vec![TrackSize::single(TrackBreadth::Px(200.0))]
            .into_iter()
            .map(TrackComponent::Single)
            .collect(),
        grid_template_rows: vec![TrackSize::single(TrackBreadth::Px(50.0))]
            .into_iter()
            .map(TrackComponent::Single)
            .collect(),
        grid_auto_rows: vec![
            TrackSize::single(TrackBreadth::Px(10.0)),
            TrackSize::single(TrackBreadth::Px(30.0)),
        ],
        ..Default::default()
    };
    let (mut tree, nodes) = grid_tree(&container, &[at(1, 1), at(1, 2), at(1, 3), at(1, 4)]);
    tree.compute(800.0, 600.0);

    for (index, (y, height)) in [(0.0, 50.0), (50.0, 10.0), (60.0, 30.0), (90.0, 10.0)]
        .into_iter()
        .enumerate()
    {
        let layout = tree.layout(nodes[index]);
        assert!(
            (layout.y() - y).abs() < 0.01,
            "row {} should start at {y}, got {}",
            index + 1,
            layout.y()
        );
        assert!(
            (layout.height() - height).abs() < 0.01,
            "row {} should be {height} tall, got {}",
            index + 1,
            layout.height()
        );
    }
}

#[test]
fn an_implicit_column_sizes_to_the_text_it_measures() {
    // An implicit track asks its contents for an intrinsic size exactly as an
    // explicit one does: `max-content` is the unwrapped line and `min-content`
    // the longest word, and the column still begins after the 60px the
    // template named.
    for (track, width, height) in [
        (TrackSize::single(TrackBreadth::MaxContent), 120.0, 10.0),
        (TrackSize::single(TrackBreadth::MinContent), 40.0, 30.0),
    ] {
        let container = ComputedStyle {
            display: Display::Grid,
            width: LengthPercentageAuto::Px(400.0),
            grid_template_columns: vec![TrackSize::single(TrackBreadth::Px(60.0))]
                .into_iter()
                .map(TrackComponent::Single)
                .collect(),
            grid_auto_columns: vec![track],
            ..Default::default()
        };
        let (mut tree, nodes) = grid_tree(&container, &[at(2, 1)]);
        tree.compute_with_measure(800.0, 600.0, |_known, available, _id, ctx, _style| {
            if ctx.map(|data| data.entity.index()) != Some(1) {
                return taffy::Size::ZERO;
            }
            measured_text(available)
        });

        let layout = tree.layout(nodes[0]);
        assert!(
            (layout.x() - 60.0).abs() < 0.01,
            "the implicit column starts after the 60px template column, got {}",
            layout.x()
        );
        assert!(
            (layout.width() - width).abs() < 0.01,
            "the implicit column should be {width} wide, got {}",
            layout.width()
        );
        assert!(
            (layout.height() - height).abs() < 0.01,
            "the text wrapped into that column should be {height} tall, got {}",
            layout.height()
        );
    }
}

#[test]
fn an_implicit_row_sizes_to_the_image_it_holds() {
    // An image is a leaf with a box of its own rather than a measured one.
    // `max-content` and the initial `auto` both hand the implicit row the
    // image's 96px, and a stated length overrides it, so the container is the
    // 50px template row plus whichever the auto longhand chose.
    for (track, container_height) in [
        (TrackSize::single(TrackBreadth::MaxContent), 146.0),
        (TrackSize::single(TrackBreadth::Auto), 146.0),
        (TrackSize::single(TrackBreadth::Px(20.0)), 70.0),
    ] {
        let container = ComputedStyle {
            display: Display::Grid,
            width: LengthPercentageAuto::Px(200.0),
            grid_template_columns: vec![TrackSize::single(TrackBreadth::Px(200.0))]
                .into_iter()
                .map(TrackComponent::Single)
                .collect(),
            grid_template_rows: vec![TrackSize::single(TrackBreadth::Px(50.0))]
                .into_iter()
                .map(TrackComponent::Single)
                .collect(),
            grid_auto_rows: vec![track],
            ..Default::default()
        };
        let image = ComputedStyle {
            width: LengthPercentageAuto::Px(96.0),
            height: LengthPercentageAuto::Px(96.0),
            ..at(1, 2)
        };
        let (mut tree, _) = grid_tree(&container, &[at(1, 1), image]);
        tree.compute(800.0, 600.0);

        let root = tree.layout(tree.root().expect("the grid container is the root"));
        assert!(
            (root.height() - container_height).abs() < 0.01,
            "the template row plus the implicit row should be {container_height} tall, got {}",
            root.height()
        );
    }
}

#[test]
fn the_two_longhands_are_the_only_source_of_an_implicit_track_size() {
    // The initial is the one-entry `auto` list rather than an empty one, so the
    // layout backend's own fallback is never what decides an implicit track,
    // and no other longhand writes these lists on the way through.
    let auto = taffy::TrackSizingFunction {
        min: taffy::MinTrackSizingFunction::auto(),
        max: taffy::MaxTrackSizingFunction::auto(),
    };
    let busy = ComputedStyle {
        display: Display::Grid,
        grid_template_columns: vec![
            TrackSize::single(TrackBreadth::Px(10.0)),
            TrackSize::single(TrackBreadth::Fr(1.0)),
        ]
        .into_iter()
        .map(TrackComponent::Single)
        .collect(),
        grid_template_rows: vec![TrackSize::single(TrackBreadth::MinContent)]
            .into_iter()
            .map(TrackComponent::Single)
            .collect(),
        box_sizing: BoxSizing::BorderBox,
        aspect_ratio: Some(2.0),
        ..Default::default()
    };
    for style in [ComputedStyle::default(), busy] {
        let mapped = computed_to_taffy(&style);
        assert_eq!(mapped.grid_auto_columns, vec![auto]);
        assert_eq!(mapped.grid_auto_rows, vec![auto]);
    }

    let stated = ComputedStyle {
        grid_auto_columns: vec![
            TrackSize::single(TrackBreadth::Px(40.0)),
            TrackSize::single(TrackBreadth::MaxContent),
        ],
        grid_auto_rows: vec![TrackSize::single(TrackBreadth::Fr(2.0))],
        ..Default::default()
    };
    let mapped = computed_to_taffy(&stated);
    assert_eq!(
        mapped.grid_auto_columns,
        vec![
            taffy::TrackSizingFunction {
                min: taffy::MinTrackSizingFunction::length(40.0),
                max: taffy::MaxTrackSizingFunction::length(40.0),
            },
            taffy::TrackSizingFunction {
                min: taffy::MinTrackSizingFunction::max_content(),
                max: taffy::MaxTrackSizingFunction::max_content(),
            },
        ]
    );
    assert_eq!(
        mapped.grid_auto_rows,
        vec![taffy::TrackSizingFunction {
            min: taffy::MinTrackSizingFunction::auto(),
            max: taffy::MaxTrackSizingFunction::fr(2.0),
        }]
    );
}
