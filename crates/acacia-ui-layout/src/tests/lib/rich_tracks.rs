fn authored_tracks(width: f32, template: &str, implicit: &str) -> ComputedStyle {
    let mut style = ComputedStyle {
        display: Display::Grid,
        width: LengthPercentageAuto::Px(width),
        ..Default::default()
    };
    for (name, text) in [
        ("grid-template-columns", template),
        ("grid-auto-columns", implicit),
    ] {
        let row = acacia_ui_style::property::registry::descriptor_by_name(name).unwrap();
        row.apply(&mut style, &row.parse_value(text).unwrap());
    }
    style
}

#[test]
fn repeated_minmax_tracks_distribute_free_space_between_fixed_columns() {
    let style = authored_tracks(200.0, "repeat(2, minmax(20px, 1fr) 30px)", "auto");
    let (mut tree, nodes) = grid_tree(&style, &[at(1, 1), at(2, 1), at(3, 1), at(4, 1)]);
    tree.compute(800.0, 600.0);
    for (node, (x, width)) in
        nodes
            .into_iter()
            .zip([(0.0, 70.0), (70.0, 30.0), (100.0, 70.0), (170.0, 30.0)])
    {
        let layout = tree.layout(node);
        assert!((layout.x() - x).abs() < 0.01, "{layout:?}");
        assert!((layout.width() - width).abs() < 0.01, "{layout:?}");
    }
}

#[test]
fn automatic_repetition_keeps_or_collapses_empty_tracks_as_the_container_changes() {
    for (width, fill_width) in [(300.0, 100.0), (450.0, 90.0)] {
        for (kind, expected) in [("auto-fill", fill_width), ("auto-fit", width)] {
            let style =
                authored_tracks(width, &format!("repeat({kind}, minmax(80px, 1fr))"), "auto");
            let (mut tree, nodes) = grid_tree(&style, &[at(1, 1)]);
            tree.compute(800.0, 600.0);
            assert!(
                (tree.layout(nodes[0]).width() - expected).abs() < 0.01,
                "{kind} at {width}"
            );
        }
    }
}

#[test]
fn fit_content_limits_measured_text_in_both_explicit_and_implicit_tracks() {
    for (template, implicit, children, expected) in [
        (
            "fit-content(60px) 1fr",
            "auto",
            vec![at(1, 1), at(2, 1)],
            vec![(0.0, 60.0), (60.0, 240.0)],
        ),
        (
            "100px",
            "minmax(20px, 40px) fit-content(60px)",
            vec![at(2, 1), at(3, 1)],
            vec![(100.0, 40.0), (140.0, 60.0)],
        ),
    ] {
        let style = authored_tracks(300.0, template, implicit);
        let (mut tree, nodes) = grid_tree(&style, &children);
        tree.compute_with_measure(800.0, 600.0, |_known, available, _id, _ctx, _style| {
            measured_text(available)
        });
        for (node, (x, width)) in nodes.into_iter().zip(expected) {
            let layout = tree.layout(node);
            assert!((layout.x() - x).abs() < 0.01, "{template}: {layout:?}");
            assert!(
                (layout.width() - width).abs() < 0.01,
                "{template}: {layout:?}"
            );
        }
    }
}
