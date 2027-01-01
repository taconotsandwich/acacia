mod split_views {
    use super::*;
    use acacia_core::Rect;
    use acacia_ui_mount::{set_presentation_binding, set_presentation_number, UIBindingValue};
    const PAGE: &str = r#"<!DOCTYPE html><html><head><style>
html,body { width:100%; height:100%; margin:0; padding:0; }
acacia-split-view {width:200px;height:80px;}
acacia-split-view.w160 {width:160px;}
acacia-split-view.w300 {width:300px;}
#first {min-width:60px;max-width:120px;}
#second {min-width:80px;}
button {width:40px;height:20px;}
</style></head><body><acacia-split-view id="split" value="0.5" acacia-bind-value="ratio" acacia-bind-open="expanded"><div id="first"><button id="child">Inside</button></div><div id="second"></div></acacia-split-view></body></html>"#;

    fn size(world: &World, entity: acacia_core::Entity, name: &str) -> Rect {
        canvas(world, entity)
            .layout_rect(world, node_index(world, entity, name))
            .unwrap()
    }
    fn ratio(world: &World, entity: acacia_core::Entity) -> f32 {
        let state = canvas(world, entity);
        let views = acacia_ui_mount::UIWorldViews::new(world);
        controls::control_value(views.tree(&state), node_index(world, entity, "#split"))
    }
    fn separator(world: &World, entity: acacia_core::Entity) -> [f32; 2] {
        let rect = size(world, entity, "#first");
        [
            rect.x() + rect.width() + controls::split::THICKNESS / 2.0,
            rect.y() + 30.0,
        ]
    }

    #[test]
    pub(super) fn split_allocates_authored_panes_without_adding_a_document_node() {
        let (mut world, entity) = navigation_world(PAGE);
        let owner = node_index(&world, entity, "#split");
        let count = canvas(&world, entity).node_count(&world);
        assert_eq!(size(&world, entity, "#first").width(), 97.0);
        assert_eq!(size(&world, entity, "#second").x(), 103.0);
        with_canvas_mut(&mut world, entity, |world, state| {
            let handle = state.element_handle(world, "split").unwrap();
            set_presentation_number(world, state, handle, 0.0).unwrap();
        });
        settle_documents(&mut world);
        assert!((size(&world, entity, "#first").width() - 60.0).abs() < 0.01);
        assert_eq!(canvas(&world, entity).node_count(&world), count);
        ui_paint_system(&mut world);
        assert_eq!(
            canvas(&world, entity)
                .geometry_cache
                .get(owner)
                .unwrap()
                .control_rects
                .len(),
            1
        );
    }

    #[test]
    pub(super) fn pointer_grab_preserves_its_offset_clamps_and_does_not_collapse_on_release() {
        let (mut world, entity) = navigation_world(PAGE);
        let point = separator(&world, entity);
        report_pointer(&mut world, PRIMARY_WINDOW_ID, point, &["LeftButton"]);
        assert_eq!(ratio(&world, entity), 0.5);
        report_pointer(
            &mut world,
            PRIMARY_WINDOW_ID,
            [190.0, point[1]],
            &["LeftButton"],
        );
        settle_documents(&mut world);
        assert!((size(&world, entity, "#first").width() - 114.0).abs() < 0.01);
        let point = separator(&world, entity);
        report_pointer(&mut world, PRIMARY_WINDOW_ID, point, &[]);
        assert!(controls::split::expanded(
            acacia_ui_mount::UIWorldViews::new(&world).tree(&canvas(&world, entity)),
            node_index(&world, entity, "#split")
        ));
        assert!(ratio(&world, entity) > 0.5);
    }

    #[test]
    fn clicking_content_does_not_begin_a_splitter_drag() {
        let (mut world, entity) = navigation_world(PAGE);
        report_pointer(
            &mut world,
            PRIMARY_WINDOW_ID,
            [150.0, 30.0],
            &["LeftButton"],
        );
        report_pointer(&mut world, PRIMARY_WINDOW_ID, [30.0, 30.0], &["LeftButton"]);
        report_pointer(&mut world, PRIMARY_WINDOW_ID, [30.0, 30.0], &[]);
        assert_eq!(ratio(&world, entity), 0.5);
    }

    #[test]
    fn clicking_empty_pane_space_leaves_the_split_alone() {
        let (mut world, entity) = navigation_world(PAGE);
        for point in [[150.0, 30.0], [60.0, 60.0]] {
            report_pointer(&mut world, PRIMARY_WINDOW_ID, point, &["LeftButton"]);
            report_pointer(&mut world, PRIMARY_WINDOW_ID, point, &[]);
            settle_documents(&mut world);
            assert!(controls::split::expanded(
                acacia_ui_mount::UIWorldViews::new(&world).tree(&canvas(&world, entity)),
                node_index(&world, entity, "#split")
            ));
            assert_eq!(ratio(&world, entity), 0.5);
            assert_eq!(size(&world, entity, "#first").width(), 97.0);
        }
    }

    #[test]
    pub(super) fn keyboard_steps_collapse_restore_and_binding_share_the_same_state() {
        let (mut world, entity) = navigation_world(PAGE);
        tab_key(&mut world);
        let owner = node_index(&world, entity, "#split");
        assert_eq!(focused(&world, entity), Some(owner));
        tap_key(&mut world, &[], "ArrowRight");
        assert!(ratio(&world, entity) > 0.5);
        let remembered = ratio(&world, entity);
        tap_key(&mut world, &[], "Enter");
        settle_documents(&mut world);
        assert_eq!(ratio(&world, entity), 0.0);
        assert_eq!(size(&world, entity, "#first").width(), 0.0);
        tap_key(&mut world, &[], "Enter");
        settle_documents(&mut world);
        assert_eq!(ratio(&world, entity), remembered);
        click(&mut world, entity, "#child");
        with_canvas_mut(&mut world, entity, |world, state| {
            set_presentation_binding(
                world,
                state,
                acacia_ui_api::UIBindingId::from_name("expanded"),
                UIBindingValue::boolean(false),
            )
            .unwrap();
            assert_eq!(state.focused_node, Some(owner));
            set_presentation_binding(
                world,
                state,
                acacia_ui_api::UIBindingId::from_name("ratio"),
                UIBindingValue::number(0.5),
            )
            .unwrap();
        });
        settle_documents(&mut world);
        assert_eq!(ratio(&world, entity), 0.5);
        assert_eq!(size(&world, entity, "#first").width(), 97.0);
    }

    #[test]
    pub(super) fn vertical_split_orientation_and_actions_are_reported_to_accessibility() {
        let markup = PAGE
            .replace("id=\"split\"", "id=\"split\" aria-orientation=\"vertical\"")
            .replace("height:80px", "height:100px")
            .replace(
                "min-width:60px;max-width:120px",
                "min-height:20px;max-height:80px",
            )
            .replace("min-width:80px", "min-height:20px");
        let (mut world, entity) = navigation_world(&markup);
        assert_eq!(size(&world, entity, "#first").height(), 47.0);
        tab_key(&mut world);
        tap_key(&mut world, &[], "ArrowRight");
        assert_eq!(ratio(&world, entity), 0.5);
        tap_key(&mut world, &[], "ArrowDown");
        assert!(ratio(&world, entity) > 0.5);
        settle_documents(&mut world);
        let owner = node_index(&world, entity, "#split");
        let tree = semantics(&mut world, entity);
        let node = tree.iter().find(|node| node.node == owner).unwrap();
        assert_eq!(node.role, acacia_ui_mount::UISemanticRole::Splitter);
        assert_eq!(
            node.state.orientation,
            Some(acacia_window::WindowAccessibilityOrientation::Vertical)
        );
        assert!(node.actions.set_value && node.actions.invoke);
        assert!(
            matches!(node.value, acacia_ui_mount::UISemanticValue::Number { min, max, .. } if (min - 20.0 / 94.0).abs() < 0.0001 && (max - 74.0 / 94.0).abs() < 0.0001)
        );
    }

    #[test]
    fn resizing_settles_the_numeric_fraction_against_authored_pane_limits() {
        let (mut world, entity) = navigation_world(PAGE);
        restyle_class(&mut world, entity, "split", "w160", true);
        assert!((size(&world, entity, "#first").width() - 74.0).abs() < 0.01);
        assert!((ratio(&world, entity) - 74.0 / 154.0).abs() < 0.0001);
        restyle_class(&mut world, entity, "split", "w300", true);
        assert!((size(&world, entity, "#first").width() - 120.0).abs() < 0.01);
        assert!((ratio(&world, entity) - 120.0 / 294.0).abs() < 0.0001);
        let before = ratio(&world, entity);
        settle_documents(&mut world);
        assert_eq!(ratio(&world, entity), before);
    }

    #[test]
    fn percentage_constraints_include_content_box_padding_and_large_numeric_writes_clamp() {
        let markup = PAGE.replace(
            "min-width:60px;max-width:120px;",
            "min-width:25%;max-width:60%;padding:0 10px;box-sizing:content-box;",
        );
        let (mut world, entity) = navigation_world(&markup);
        assert!((size(&world, entity, "#first").width() - 97.0).abs() < 0.01);
        with_canvas_mut(&mut world, entity, |world, state| {
            let handle = state.element_handle(world, "split").unwrap();
            set_presentation_number(world, state, handle, -f64::MAX).unwrap();
        });
        settle_documents(&mut world);
        assert!((size(&world, entity, "#first").width() - 70.0).abs() < 0.01);
        with_canvas_mut(&mut world, entity, |world, state| {
            set_presentation_binding(
                world,
                state,
                acacia_ui_api::UIBindingId::from_name("ratio"),
                UIBindingValue::number(f64::MAX),
            )
            .unwrap();
        });
        settle_documents(&mut world);
        assert!((size(&world, entity, "#first").width() - 114.0).abs() < 0.01);
    }

    #[test]
    fn projected_split_fraction_and_expansion_follow_the_record_fields() {
        let markup = r#"<!DOCTYPE html><html><head><template name="row"><acacia-split-view id="split" acacia-item-key="$key" acacia-bind-value="$item.ratio" acacia-bind-open="$item.expanded"><div></div><div></div></acacia-split-view></template></head><body><div id="list" acacia-items="rows" acacia-item-template="row"></div></body></html>"#;
        let (mut world, entity) = navigation_world(markup);
        let collection = acacia_ui_api::UICollectionId::from_name("rows");
        let key = acacia_ui_mount::UISelectionKey::Integer(1);
        let record = |expanded| {
            acacia_ui_mount::UICollectionRecord::new(
                key.clone(),
                vec![
                    (
                        acacia_ui_api::UICollectionFieldId::from_name("ratio"),
                        UIBindingValue::number(0.75),
                    ),
                    (
                        acacia_ui_api::UICollectionFieldId::from_name("expanded"),
                        UIBindingValue::boolean(expanded),
                    ),
                ],
            )
        };
        with_canvas_mut(&mut world, entity, |world, state| {
            acacia_ui_mount::replace_presentation_collection(world, state, collection, vec![record(false)]).unwrap();
            let list = state.element_handle(world, "list").unwrap();
            let split = state.collection_item_handle(world, list, &key, "split").unwrap();
            assert_eq!(acacia_ui_mount::presentation_number(world, state, split), Ok(0.0));
            acacia_ui_mount::replace_presentation_collection(world, state, collection, vec![record(true)]).unwrap();
            assert_eq!(acacia_ui_mount::presentation_number(world, state, split), Ok(0.75));
        });
    }
}
