use acacia_core::engine::EntityBits;

#[test]
fn logical_size_and_box_shorthands_expand_for_horizontal_tb() {
    assert_eq!(
        properties(".x { inline-size: 120px; block-size: 60px; min-inline-size: 20px; max-block-size: 200px; }"),
        vec![
            CssProperty::Width(LengthPercentageAuto::Px(120.0)),
            CssProperty::Height(LengthPercentageAuto::Px(60.0)),
            CssProperty::MinWidth(LengthPercentageAuto::Px(20.0)),
            CssProperty::MaxHeight(LengthPercentageAuto::Px(200.0)),
        ]
    );
    assert_eq!(
        properties(".x { margin-inline: 10px 20px; padding-block: 5px; }"),
        vec![
            CssProperty::MarginLeft(LengthPercentageAuto::Px(10.0)),
            CssProperty::MarginRight(LengthPercentageAuto::Px(20.0)),
            CssProperty::PaddingTop(LengthPercentage::Px(5.0)),
            CssProperty::PaddingBottom(LengthPercentage::Px(5.0)),
        ]
    );
    assert_eq!(
        properties(".x { border-inline-width: 2px 4px; border-block-style: solid dashed; }"),
        vec![
            CssProperty::BorderLeftWidth(LengthPercentage::Px(2.0)),
            CssProperty::BorderRightWidth(LengthPercentage::Px(4.0)),
            CssProperty::BorderTopStyle(BorderStyle::Solid),
            CssProperty::BorderBottomStyle(BorderStyle::Dashed),
        ]
    );
}

#[test]
fn inline_logical_box_shorthands_flip_under_rtl() {
    let sheet = parse_stylesheet(
        "div { direction: rtl; margin-inline-start: 10px; margin-inline-end: 20px; \
         padding-inline-start: 6px; padding-inline-end: 14px; \
         border-inline-start-width: 3px; border-inline-end-width: 5px; }",
    )
    .unwrap();
    struct RtlDom;
    impl crate::selector::DomAccess for RtlDom {
        fn tag(&self, _idx: acacia_core::Entity) -> &str {
            "div"
        }
        fn id(&self, _idx: acacia_core::Entity) -> Option<&str> {
            None
        }
        fn classes(&self, _idx: acacia_core::Entity) -> &[String] {
            &[]
        }
        fn pseudo_state(&self, _idx: acacia_core::Entity) -> crate::pseudo::PseudoState {
            crate::pseudo::PseudoState::empty()
        }
        fn parent_idx(&self, _idx: acacia_core::Entity) -> Option<acacia_core::Entity> {
            None
        }
        fn child_count(&self, _idx: acacia_core::Entity) -> usize {
            0
        }
        fn child_at(&self, _idx: acacia_core::Entity, _pos: usize) -> Option<acacia_core::Entity> {
            None
        }
    }
    let style = crate::cascade::StyleResolver::resolve(
        &RtlDom,
        acacia_core::Entity::new(0, 1),
        None,
        &[sheet],
        crate::cascade::StyleContext::on(crate::media::MediaEnvironment::default()),
    );
    assert_eq!(style.margin.right, LengthPercentageAuto::Px(10.0));
    assert_eq!(style.margin.left, LengthPercentageAuto::Px(20.0));
    assert_eq!(style.padding.right, LengthPercentage::Px(6.0));
    assert_eq!(style.padding.left, LengthPercentage::Px(14.0));
}

#[test]
fn grid_shorthand_and_grid_gap_aliases() {
    let gap = properties(".x { grid-gap: 4px 12px; }");
    assert_eq!(
        gap,
        vec![
            CssProperty::RowGap(LengthPercentage::Px(4.0)),
            CssProperty::ColumnGap(LengthPercentage::Px(12.0)),
        ]
    );
    assert_eq!(single_property(".x { grid-row-gap: 6px; }"), CssProperty::RowGap(LengthPercentage::Px(6.0)));
    assert_eq!(
        single_property(".x { grid-column-gap: 8px; }"),
        CssProperty::ColumnGap(LengthPercentage::Px(8.0))
    );

    let flow_rows = properties(".x { grid: auto-flow dense 40px / 1fr 2fr; }");
    assert!(flow_rows.contains(&CssProperty::GridAutoFlow(GridAutoFlow::RowDense)));
    assert!(flow_rows.contains(&CssProperty::GridAutoRows(vec![TrackSize::single(TrackBreadth::Px(40.0))])));

    let flow_cols = properties(".x { grid: 50px / auto-flow 80px; }");
    assert!(flow_cols.contains(&CssProperty::GridAutoFlow(GridAutoFlow::Column)));
    assert!(flow_cols.contains(&CssProperty::GridAutoColumns(vec![TrackSize::single(TrackBreadth::Px(80.0))])));
}

#[test]
fn stretch_sizing_and_alignment_additions() {
    assert_eq!(
        single_property(".x { width: stretch; }"),
        CssProperty::Width(LengthPercentageAuto::Stretch)
    );
    assert_eq!(
        single_property(".x { align-items: auto; }"),
        CssProperty::AlignItems(AlignItems::Normal)
    );
    assert_eq!(
        single_property(".x { align-items: first baseline; }"),
        CssProperty::AlignItems(AlignItems::FirstBaseline)
    );
    assert_eq!(
        single_property(".x { align-items: last baseline; }"),
        CssProperty::AlignItems(AlignItems::LastBaseline)
    );
    assert_eq!(
        single_property(".x { justify-self: left; }"),
        CssProperty::JustifySelf(Some(AlignItems::Left))
    );
    assert_eq!(
        single_property(".x { justify-self: safe right; }"),
        CssProperty::JustifySelf(Some(AlignItems::SafeRight))
    );
    assert_eq!(
        single_property(".x { align-items: unsafe center; }"),
        CssProperty::AlignItems(AlignItems::UnsafeCenter)
    );
    assert_eq!(
        single_property(".x { justify-content: safe center; }"),
        CssProperty::JustifyContent(JustifyContent::SafeCenter)
    );
    assert_eq!(
        single_property(".x { align-content: unsafe flex-end; }"),
        CssProperty::AlignContent(AlignContent::UnsafeFlexEnd)
    );
}

#[test]
fn anchor_size_parses_in_sizes_margins_and_insets() {
    let CssProperty::Width(LengthPercentageAuto::Calc(width)) =
        single_property(".x { width: anchor-size(--a width, 100px); }")
    else {
        panic!("width should accept anchor-size()");
    };
    assert_eq!(width.format_css(), "anchor-size(--a width, 100px)");
    assert!(width.reads_anchor());

    let CssProperty::Height(LengthPercentageAuto::Calc(height)) =
        single_property(".x { height: calc(anchor-size(block) + 12px); }")
    else {
        panic!("height should accept anchor-size() in calc()");
    };
    assert_eq!(height.format_css(), "calc(anchor-size(block) + 12px)");

    let CssProperty::MarginLeft(LengthPercentageAuto::Calc(margin)) =
        single_property(".x { margin-left: anchor-size(inline); }")
    else {
        panic!("margin-left should accept anchor-size()");
    };
    assert_eq!(margin.format_css(), "anchor-size(inline)");

    let CssProperty::Top(LengthPercentageAuto::Calc(top)) =
        single_property(".x { top: anchor-size(--a height, 20px); }")
    else {
        panic!("top should accept anchor-size()");
    };
    assert_eq!(top.format_css(), "anchor-size(--a height, 20px)");

    assert!(parse_decl_list("padding-left", "anchor-size(--a width)").is_err());
    assert!(parse_decl_list("width", "anchor(--a right)").is_err());
}
