mod radio_progress {
    use super::*;

    const PAGE: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
fieldset { display: flex; width: 160px; height: 20px; margin: 0; padding: 0; border-width: 0; }
input, button { width: 40px; height: 20px; }
progress { width: 100px; height: 10px; }
</style></head><body>
<fieldset id="group">
<input id="a" type="radio" name="choice" value="a" checked>
<input id="b" type="radio" name="choice" value="b" disabled>
<input id="c" type="radio" name="choice" value="c" checked>
</fieldset>
<button id="after"></button><progress id="bar" max="10" value="4"></progress>
</body></html>"#;

    fn checked(world: &World, canvas: acacia_core::Entity, selector: &str) -> bool {
        world
            .resource::<UIDocumentStore>()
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
        assert!(!checked(&world, canvas, "#a"));
        assert!(checked(&world, canvas, "#c"));
        hold_keys(&mut world, &["Tab"]);
        assert_eq!(
            world
                .resource::<UIDocumentStore>()
                .get(canvas)
                .unwrap()
                .focused_node,
            Some(last)
        );
        hold_keys(&mut world, &[]);
        hold_keys(&mut world, &["ArrowRight"]);
        assert_eq!(
            world
                .resource::<UIDocumentStore>()
                .get(canvas)
                .unwrap()
                .focused_node,
            Some(first)
        );
        assert!(checked(&world, canvas, "#a"));
        assert!(!checked(&world, canvas, "#c"));
        assert_eq!(
            addressed_change(&world, UIPropertyId::VALUE),
            vec![(canvas, first)]
        );
        hold_keys(&mut world, &[]);
        hold_keys(&mut world, &["ArrowRight"]);
        assert_eq!(
            world
                .resource::<UIDocumentStore>()
                .get(canvas)
                .unwrap()
                .focused_node,
            Some(last)
        );
        assert_eq!(
            addressed_change(&world, UIPropertyId::VALUE),
            vec![(canvas, last)]
        );
        hold_keys(&mut world, &[]);
        hold_keys(&mut world, &["Tab"]);
        let after = node_index(&world, canvas, "#after");
        assert_eq!(
            world
                .resource::<UIDocumentStore>()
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
        assert!(addressed_change(&world, UIPropertyId::VALUE).is_empty());
        let group = node_index(&world, canvas, "#group");
        world
            .resource_mut::<UIDocumentStore>()
            .get_mut(canvas)
            .unwrap()
            .live_node_mut(group)
            .unwrap()
            .set_value("disabled", "true");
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
            let store = world.resource::<UIDocumentStore>();
            let state = store.get(canvas).unwrap();
            let semantic = state
                .semantics()
                .iter()
                .find(|node| node.node == bar)
                .unwrap();
            assert_eq!(semantic.role, acacia_ui_mount::UISemanticRole::Progress);
            assert_eq!(
                semantic.value,
                acacia_ui_mount::UISemanticValue::Number {
                    value: 4.0,
                    min: 0.0,
                    max: 10.0
                }
            );
            assert!(
                !semantic.actions.invoke && !semantic.actions.set_value && !semantic.actions.focus
            );
            let fill = &state.geometry_cache.get(bar).unwrap().control_parts[0];
            assert_eq!(fill.layout.width, 40.0);
        }
        world
            .resource_mut::<UIDocumentStore>()
            .get_mut(canvas)
            .unwrap()
            .live_node_mut(bar)
            .unwrap()
            .set_value("value", "");
        settle_documents(&mut world);
        ui_semantics_system(&mut world);
        ui_paint_system(&mut world);
        let store = world.resource::<UIDocumentStore>();
        let state = store.get(canvas).unwrap();
        let semantic = state
            .semantics()
            .iter()
            .find(|node| node.node == bar)
            .unwrap();
        assert!(semantic.state.indeterminate);
        assert_eq!(semantic.value, acacia_ui_mount::UISemanticValue::None);
        assert_eq!(
            state.geometry_cache.get(bar).unwrap().control_parts[0].layout.width,
            100.0
        );
    }

    #[test]
    pub(super) fn radios_scope_to_form_and_nameless_radios_stay_independent() {
        let markup = r#"<!DOCTYPE html><html><head><style>
        html, body { margin: 0; padding: 0; width: 200px; height: 200px; }
        form { display: flex; width: 100px; height: 20px; }
        input { width: 20px; height: 20px; }
        </style></head><body>
        <form id="f1">
          <input id="r1" type="radio" name="g" checked>
          <input id="r2" type="radio" name="g">
        </form>
        <form id="f2">
          <input id="r3" type="radio" name="g" checked>
          <input id="u1" type="radio" checked>
          <input id="u2" type="radio">
        </form>
        </body></html>"#;
        let (mut world, canvas) = navigation_world(markup);
        let r2 = node_index(&world, canvas, "#r2");
        let u2 = node_index(&world, canvas, "#u2");
        {
            let store = world.resource_mut::<UIDocumentStore>();
            let state = store.get_mut(canvas).unwrap();
            assert_eq!(controls::radio::select(state, r2), Some((r2, "on".to_owned())));
            assert_eq!(controls::radio::select(state, u2), Some((u2, "on".to_owned())));
        }
        assert!(!checked(&world, canvas, "#r1"), "same-name radio in same form unchecks");
        assert!(checked(&world, canvas, "#r2"));
        assert!(checked(&world, canvas, "#r3"), "same name in other form stays checked");
        assert!(checked(&world, canvas, "#u1"), "nameless radios never group even inside a form");
        assert!(checked(&world, canvas, "#u2"));
    }
}
