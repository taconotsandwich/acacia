mod radio_progress {
    use super::*;

    const PAGE: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
radio-group { display: flex; width: 160px; height: 20px; }
radio, button { width: 40px; height: 20px; }
progress { width: 100px; height: 10px; }
</style></head><body>
<radio-group id="group"><radio id="a" value="a" checked></radio><radio id="b" value="b" disabled></radio><radio id="c" value="c" checked></radio></radio-group>
<button id="after"></button><progress id="bar" min="0" max="10" value="4"></progress>
</body></html>"#;

    fn checked(world: &World, canvas: acacia_core::Entity, selector: &str) -> bool {
        world
            .resource::<UiDocumentStore>()
            .get(canvas)
            .unwrap()
            .is_checked(node_index(world, canvas, selector))
    }

    #[test]
    pub(super) fn a_radio_group_normalizes_authored_selection_and_arrows_wrap_past_disabled_members(
    ) {
        let (mut world, canvas) = navigation_world(PAGE);
        let first = node_index(&world, canvas, "#a");
        let last = node_index(&world, canvas, "#c");
        let group = node_index(&world, canvas, "#group");
        assert!(!checked(&world, canvas, "#a"));
        assert!(checked(&world, canvas, "#c"));
        hold_keys(&mut world, &["Tab"]);
        assert_eq!(
            world
                .resource::<UiDocumentStore>()
                .get(canvas)
                .unwrap()
                .focused_node,
            Some(last)
        );
        hold_keys(&mut world, &[]);
        hold_keys(&mut world, &["ArrowRight"]);
        assert_eq!(
            world
                .resource::<UiDocumentStore>()
                .get(canvas)
                .unwrap()
                .focused_node,
            Some(first)
        );
        assert!(checked(&world, canvas, "#a"));
        assert!(!checked(&world, canvas, "#c"));
        assert_eq!(
            addressed_change(&world, UiPropertyId::VALUE),
            vec![(canvas, group)]
        );
        hold_keys(&mut world, &[]);
        hold_keys(&mut world, &["ArrowRight"]);
        assert_eq!(
            world
                .resource::<UiDocumentStore>()
                .get(canvas)
                .unwrap()
                .focused_node,
            Some(last)
        );
        assert_eq!(
            addressed_change(&world, UiPropertyId::VALUE),
            vec![(canvas, group)]
        );
        hold_keys(&mut world, &[]);
        hold_keys(&mut world, &["Tab"]);
        let after = node_index(&world, canvas, "#after");
        assert_eq!(
            world
                .resource::<UiDocumentStore>()
                .get(canvas)
                .unwrap()
                .focused_node,
            Some(after)
        );
    }

    #[test]
    fn clicking_a_selected_radio_is_idempotent_and_disabled_group_members_reject_input() {
        let (mut world, canvas) = navigation_world(PAGE);
        report_pointer(
            &mut world,
            PRIMARY_WINDOW_ID,
            [100.0, 10.0],
            &["LeftButton"],
        );
        report_pointer(&mut world, PRIMARY_WINDOW_ID, [100.0, 10.0], &[]);
        assert!(checked(&world, canvas, "#c"));
        assert!(addressed_change(&world, UiPropertyId::VALUE).is_empty());
        let group = node_index(&world, canvas, "#group");
        world
            .resource_mut::<UiDocumentStore>()
            .get_mut(canvas)
            .unwrap()
            .set_value_at(group, "disabled", "true");
        settle_documents(&mut world);
        report_pointer(&mut world, PRIMARY_WINDOW_ID, [20.0, 10.0], &["LeftButton"]);
        report_pointer(&mut world, PRIMARY_WINDOW_ID, [20.0, 10.0], &[]);
        assert!(!checked(&world, canvas, "#a"));
        assert!(checked(&world, canvas, "#c"));
    }

    #[test]
    pub(super) fn progress_paint_and_accessibility_share_the_clamped_value_and_indeterminate_state()
    {
        let (mut world, canvas) = navigation_world(PAGE);
        let bar = node_index(&world, canvas, "#bar");
        ui_semantics_system(&mut world);
        ui_paint_system(&mut world);
        {
            let store = world.resource::<UiDocumentStore>();
            let state = store.get(canvas).unwrap();
            let semantic = state
                .semantics()
                .iter()
                .find(|node| node.node == bar)
                .unwrap();
            assert_eq!(semantic.role, acacia_ui_mount::UiSemanticRole::Progress);
            assert_eq!(
                semantic.value,
                acacia_ui_mount::UiSemanticValue::Number {
                    value: 4.0,
                    min: 0.0,
                    max: 10.0
                }
            );
            assert!(
                !semantic.actions.invoke && !semantic.actions.set_value && !semantic.actions.focus
            );
            let rect = state.geometry_cache.get(bar).unwrap().control_rects[0];
            assert_eq!(rect.size[0], 40.0);
        }
        world
            .resource_mut::<UiDocumentStore>()
            .get_mut(canvas)
            .unwrap()
            .set_value_at(bar, "indeterminate", "true");
        settle_documents(&mut world);
        ui_semantics_system(&mut world);
        ui_paint_system(&mut world);
        let store = world.resource::<UiDocumentStore>();
        let state = store.get(canvas).unwrap();
        let semantic = state
            .semantics()
            .iter()
            .find(|node| node.node == bar)
            .unwrap();
        assert!(semantic.state.indeterminate);
        assert_eq!(semantic.value, acacia_ui_mount::UiSemanticValue::None);
        assert_eq!(
            state.geometry_cache.get(bar).unwrap().control_rects[0].size[0],
            100.0
        );
    }
}
