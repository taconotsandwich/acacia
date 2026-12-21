use super::{computed_to_taffy, computed_to_taffy_for_element};
use acacia_ui_style::{
    AlignContent, AlignItems, ComputedStyle, GridEdge, GridPlacementSpec, GridTemplateAreas, JustifyContent,
    LengthPercentageAuto, TrackBreadth, TrackComponent, TrackSize,
};
use taffy::prelude::TaffyMaxContent;

#[test]
fn converts_grid_areas_spans_named_lines_and_alignment() {
    let mut style = ComputedStyle {
        display: acacia_ui_style::Display::Grid,
        justify_content: JustifyContent::Start,
        justify_items: AlignItems::SelfEnd,
        justify_self: Some(AlignItems::SelfStart),
        align_items: AlignItems::Normal,
        align_content: AlignContent::End,
        max_width: LengthPercentageAuto::None,
        min_width: LengthPercentageAuto::MinContent,
        flex_basis: LengthPercentageAuto::Content,
        grid_template_columns: vec![
            TrackComponent::LineNames(vec![String::from("left")]),
            TrackComponent::Single(TrackSize::single(TrackBreadth::Px(100.0))),
            TrackComponent::LineNames(vec![String::from("right")]),
        ],
        grid_template_areas: GridTemplateAreas(vec![
            vec![Some(String::from("head")), Some(String::from("head"))],
            vec![None, Some(String::from("main"))],
        ]),
        grid_column_placement: GridPlacementSpec {
            start: GridEdge::Span(2),
            end: GridEdge::Named(String::from("right")),
        },
        ..Default::default()
    };
    style.grid_row_placement = GridPlacementSpec {
        start: GridEdge::Named(String::from("head")),
        end: GridEdge::Named(String::from("head")),
    };

    let taffy = computed_to_taffy(&style);
    assert_eq!(taffy.justify_content, taffy::JustifyContent::START);
    assert_eq!(taffy.justify_items, taffy::AlignItems::SELF_END);
    assert_eq!(taffy.justify_self, Some(taffy::AlignItems::SELF_START));
    assert_eq!(taffy.align_items, taffy::AlignItems::NORMAL);
    assert_eq!(taffy.align_content, taffy::AlignContent::END);
    assert_eq!(taffy.max_size.width, taffy::LengthPercentageAuto::auto());
    assert_eq!(taffy.min_size.width, taffy::LengthPercentageAuto::auto());
    assert_eq!(taffy.flex_basis, taffy::Dimension::content());
    assert_eq!(taffy.grid_template_columns.len(), 1);
    assert_eq!(
        taffy
            .grid_template_column_names
            .iter()
            .map(|names| names.iter().map(String::as_str).collect::<Vec<_>>())
            .collect::<Vec<_>>(),
        vec![vec!["left"], vec!["right"]]
    );
    let areas = taffy.grid_template_areas.as_ref().expect("grid areas");
    assert_eq!((areas.row_count, areas.column_count, areas.areas.len()), (2, 2, 2));
    assert_eq!(taffy.grid_column.start, taffy::GridPlacement::Span(2));
    assert_eq!(
        taffy.grid_column.end,
        taffy::GridPlacement::NamedLine("right".into(), 0)
    );
    assert_eq!(taffy.grid_row.start, taffy::GridPlacement::NamedLine("head".into(), 0));
    assert_eq!(taffy.grid_row.end, taffy::GridPlacement::NamedLine("head".into(), 0));
}

#[test]
fn direction_rtl_maps_to_taffy_rtl_and_reverses_flex_row_order() {
    let mut tree: taffy::TaffyTree<()> = taffy::TaffyTree::new();
    let parent_style = ComputedStyle {
        display: acacia_ui_style::Display::Flex,
        direction: acacia_text::Direction::Rtl,
        width: LengthPercentageAuto::Px(200.0),
        height: LengthPercentageAuto::Px(40.0),
        ..ComputedStyle::default()
    };
    let converted = computed_to_taffy(&parent_style);
    assert_eq!(converted.direction, taffy::Direction::Rtl);
    let c1 = tree
        .new_leaf(taffy::Style {
            size: taffy::Size {
                width: taffy::Dimension::length(50.0),
                height: taffy::Dimension::length(20.0),
            },
            ..Default::default()
        })
        .unwrap();
    let c2 = tree
        .new_leaf(taffy::Style {
            size: taffy::Size {
                width: taffy::Dimension::length(70.0),
                height: taffy::Dimension::length(20.0),
            },
            ..Default::default()
        })
        .unwrap();
    let root = tree.new_with_children(converted.into(), &[c1, c2]).unwrap();
    tree.compute_layout(root, taffy::Size::MAX_CONTENT).unwrap();
    let l1 = tree.layout(c1).unwrap();
    let l2 = tree.layout(c2).unwrap();
    assert!(
        (l1.location.x - 150.0).abs() < 0.01,
        "expected c1 at x=150 in RTL, got {}",
        l1.location.x
    );
    assert!(
        (l2.location.x - 80.0).abs() < 0.01,
        "expected c2 at x=80 in RTL, got {}",
        l2.location.x
    );
}

#[test]
fn replaced_inline_maps_to_flow_root_and_preserves_dimensions() {
    let style = ComputedStyle {
        display: acacia_ui_style::Display::Inline,
        width: LengthPercentageAuto::Px(64.0),
        height: LengthPercentageAuto::Px(32.0),
        ..ComputedStyle::default()
    };
    let converted = computed_to_taffy_for_element(&style, true);
    assert_eq!(converted.display, taffy::Display::FlowRoot);
    assert!(converted.item_is_replaced);
    assert_eq!(converted.size.width, taffy::Dimension::length(64.0));
    assert_eq!(converted.size.height, taffy::Dimension::length(32.0));
}

#[test]
fn non_replaced_inline_ignores_dimensions_vertical_margins_overflow_and_align_content() {
    let style = ComputedStyle {
        display: acacia_ui_style::Display::Inline,
        width: LengthPercentageAuto::Px(120.0),
        height: LengthPercentageAuto::Px(40.0),
        min_width: LengthPercentageAuto::Px(50.0),
        min_height: LengthPercentageAuto::Px(20.0),
        max_width: LengthPercentageAuto::Px(200.0),
        max_height: LengthPercentageAuto::Px(80.0),
        aspect_ratio: Some(2.0),
        margin: acacia_ui_style::Sides {
            top: LengthPercentageAuto::Px(12.0),
            right: LengthPercentageAuto::Px(8.0),
            bottom: LengthPercentageAuto::Px(14.0),
            left: LengthPercentageAuto::Px(6.0),
        },
        overflow_x: acacia_ui_style::Overflow::Hidden,
        overflow_y: acacia_ui_style::Overflow::Scroll,
        align_content: AlignContent::Center,
        ..ComputedStyle::default()
    };
    let converted = computed_to_taffy_for_element(&style, false);
    assert_eq!(converted.size.width, taffy::Dimension::auto());
    assert_eq!(converted.size.height, taffy::Dimension::auto());
    assert_eq!(converted.min_size.width, taffy::LengthPercentageAuto::auto());
    assert_eq!(converted.min_size.height, taffy::LengthPercentageAuto::auto());
    assert_eq!(converted.max_size.width, taffy::LengthPercentageAuto::auto());
    assert_eq!(converted.max_size.height, taffy::LengthPercentageAuto::auto());
    assert_eq!(converted.aspect_ratio, None);
    assert_eq!(converted.margin.top, taffy::LengthPercentageAuto::length(0.0));
    assert_eq!(converted.margin.bottom, taffy::LengthPercentageAuto::length(0.0));
    assert_eq!(converted.margin.left, taffy::LengthPercentageAuto::length(6.0));
    assert_eq!(converted.margin.right, taffy::LengthPercentageAuto::length(8.0));
    assert_eq!(converted.overflow.x, taffy::Overflow::Visible);
    assert_eq!(converted.overflow.y, taffy::Overflow::Visible);
    assert_eq!(converted.align_content, taffy::AlignContent::NORMAL);
}

#[test]
fn table_columns_make_no_box_and_captions_establish_a_formatting_context() {
    let with = |display| ComputedStyle {
        display,
        ..Default::default()
    };
    for display in [
        acacia_ui_style::Display::TableColumn,
        acacia_ui_style::Display::TableColumnGroup,
    ] {
        assert_eq!(
            computed_to_taffy(&with(display)).display,
            taffy::Display::None,
            "{display:?}"
        );
    }
    assert_eq!(
        computed_to_taffy(&with(acacia_ui_style::Display::TableCaption)).display,
        taffy::Display::FlowRoot
    );
}

#[test]
fn alignment_defaults_vertical_left_right_and_last_baseline_fallback() {
    let default = computed_to_taffy(&ComputedStyle::default());
    assert_eq!(default.justify_content, taffy::JustifyContent::NORMAL);
    assert_eq!(default.align_items, taffy::AlignItems::NORMAL);

    for direction in [acacia_text::Direction::Ltr, acacia_text::Direction::Rtl] {
        for jc in [
            JustifyContent::Left,
            JustifyContent::Right,
            JustifyContent::SafeLeft,
            JustifyContent::SafeRight,
        ] {
            let style = ComputedStyle {
                display: acacia_ui_style::Display::Flex,
                flex_direction: acacia_ui_style::FlexDirection::Column,
                direction,
                justify_content: jc,
                ..Default::default()
            };
            let converted = computed_to_taffy(&style);
            assert_eq!(
                converted.justify_content.keyword,
                taffy::AlignContentKeyword::Start,
                "column flex justify-content {jc:?} in {direction:?} must fall back to start"
            );
        }
    }

    let col_align = ComputedStyle {
        display: acacia_ui_style::Display::Flex,
        flex_direction: acacia_ui_style::FlexDirection::Column,
        direction: acacia_text::Direction::Rtl,
        align_items: AlignItems::Right,
        ..Default::default()
    };
    assert_eq!(computed_to_taffy(&col_align).align_items, taffy::AlignItems::START);

    let abs_last_baseline = ComputedStyle {
        position: acacia_ui_style::Position::Absolute,
        align_self: Some(AlignItems::LastBaseline),
        justify_self: Some(AlignItems::LastBaseline),
        ..Default::default()
    };
    let converted = computed_to_taffy(&abs_last_baseline);
    assert_eq!(converted.align_self, Some(taffy::AlignItems::END));
    assert_eq!(converted.justify_self, Some(taffy::AlignItems::END));
}
