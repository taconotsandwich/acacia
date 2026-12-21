// Where menus are native, a select with `appearance: auto` and one choice
// opens the OS picker: one context menu request below the select, its options
// as items. The answer arrives on a later frame and is read by id, so other
// context menus of the window keep theirs.

use super::*;
use acacia_ui_mount::UISelectionKey;
use acacia_ui_mount::systems::controls::select as control;
use acacia_window::{PRIMARY_WINDOW_ID, WindowMenu, WindowMenuEntry, WindowMenuItem, WindowMenus};

/// A select at logical (40, 30), 120 by 28, on a window of scale 2.
const PAGE: &str = r#"<!DOCTYPE html><html><head><style>
    html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
    #pick { position: absolute; left: 40px; top: 30px; width: 120px; height: 28px; }
</style></head><body><select id="pick">
    <option value="alpha" selected>Alpha</option>
    <option value="beta">Beta</option>
    <option value="disabled" disabled>Disabled</option>
    <option value="hidden" style="display: none">Hidden</option>
</select></body></html>"#;

/// Physical (200, 88) is logical (100, 44), inside `#pick`.
const ON_PICK: [f32; 2] = [200.0, 88.0];

fn native_world() -> (World, acacia_core::Entity) {
    let (mut world, entity) = input_canvas_scaled(PAGE, 800, 600, 2.0);
    let mut menus = WindowMenus::default();
    menus.set_native(true);
    world.insert_resource(menus);
    (world, entity)
}

fn active(world: &World, select: Entity) -> Option<UISelectionKey> {
    world
        .get::<acacia_ui_mount::components::UIControlState>(select)
        .unwrap()
        .select
        .active
        .clone()
}

#[test]
fn a_native_picker_lists_the_eligible_options_and_applies_the_one_chosen() {
    let (mut world, entity) = native_world();
    let select = node_index(&world, entity, "#pick");
    let popup = {
        let views = acacia_ui_mount::UIWorldViews::new(&world);
        let state = canvas(&world, entity);
        control::popup(views.tree(&state), select).unwrap()
    };

    click_at(&mut world, ON_PICK);

    {
        let views = acacia_ui_mount::UIWorldViews::new(&world);
        let state = canvas(&world, entity);
        assert!(!views.tree(&state).is_open_popup(popup));
    }
    assert_eq!(active(&world, select), Some(UISelectionKey::Text("alpha".into())));
    let requests = world.resource_mut::<WindowMenus>().take_context_requests();
    assert_eq!(requests.len(), 1);
    let request = &requests[0];
    assert_eq!(request.window, PRIMARY_WINDOW_ID);
    assert_eq!(request.position, [40.0, 58.0]);
    let items: Vec<_> = request
        .menu
        .entries
        .iter()
        .filter_map(|entry| match entry {
            WindowMenuEntry::Item(item) => Some((item.id.as_str(), item.label.as_str(), item.enabled, item.checked)),
            _ => None,
        })
        .collect();
    assert_eq!(
        items,
        vec![("alpha", "Alpha", true, Some(true)), ("beta", "Beta", true, None)]
    );

    assert!(
        world
            .resource_mut::<WindowMenus>()
            .finish_context(PRIMARY_WINDOW_ID, request.id, Ok(Some("beta".into())))
    );
    hover_at(&mut world, ON_PICK);

    let state = canvas(&world, entity);
    assert_eq!(
        state.selection_at(&world, select).keys,
        vec![UISelectionKey::Text("beta".into())]
    );
    assert_eq!(
        world
            .get::<acacia_ui_mount::components::UIControlState>(select)
            .unwrap()
            .select
            .active,
        None
    );
    drop(state);
    assert!(frame_kinds(&world).contains(&(UIEventId::Change, UIEventPhase::End)));
}

#[test]
fn a_dismissed_native_picker_only_clears_the_active_option() {
    let (mut world, entity) = native_world();
    let select = node_index(&world, entity, "#pick");

    click_at(&mut world, ON_PICK);
    let request = world.resource_mut::<WindowMenus>().take_context_requests().remove(0);
    assert!(
        world
            .resource_mut::<WindowMenus>()
            .finish_context(PRIMARY_WINDOW_ID, request.id, Ok(None))
    );
    hover_at(&mut world, ON_PICK);

    assert_eq!(
        canvas(&world, entity).selection_at(&world, select).keys,
        vec![UISelectionKey::Text("alpha".into())]
    );
    assert_eq!(active(&world, select), None);
    assert!(!frame_kinds(&world).contains(&(UIEventId::Change, UIEventPhase::End)));
}

#[test]
fn reopening_a_native_picker_leaves_no_answer_for_the_one_it_replaced() {
    let (mut world, entity) = native_world();
    let select = node_index(&world, entity, "#pick");

    click_at(&mut world, ON_PICK);
    let first = world.resource_mut::<WindowMenus>().take_context_requests().remove(0);
    click_at(&mut world, ON_PICK);
    let second = world.resource_mut::<WindowMenus>().take_context_requests().remove(0);

    assert_ne!(first.id, second.id);
    assert_eq!(
        world
            .get::<acacia_ui_mount::components::UIControlState>(select)
            .unwrap()
            .select
            .native_menu,
        Some((PRIMARY_WINDOW_ID, second.id))
    );
    assert!(
        world
            .resource_mut::<WindowMenus>()
            .take_context_results(PRIMARY_WINDOW_ID)
            .is_empty()
    );
}

#[test]
fn the_authored_picker_opens_without_native_menus_or_for_appearance_none_or_multiple() {
    for (native, css, attrs) in [
        (false, "", ""),
        (true, "select { appearance: none; }", ""),
        (true, "", "multiple"),
    ] {
        let doc = format!(
            r#"<!DOCTYPE html><html><head><style>
                html, body {{ margin: 0; padding: 0; width: 100%; height: 100%; }}
                #pick {{ position: absolute; left: 20px; top: 20px; width: 120px; height: 28px; }}
                {css}
            </style></head><body><select id="pick" {attrs}>
                <option value="one" selected>One</option>
                <option value="two">Two</option>
            </select></body></html>"#
        );
        let (mut world, entity) = input_canvas_scaled(&doc, 400, 300, 1.0);
        let mut menus = WindowMenus::default();
        menus.set_native(native);
        world.insert_resource(menus);

        let select = node_index(&world, entity, "#pick");
        let popup = {
            let views = acacia_ui_mount::UIWorldViews::new(&world);
            let state = canvas(&world, entity);
            control::popup(views.tree(&state), select).unwrap()
        };
        click_at(&mut world, [60.0, 34.0]);

        {
            let views = acacia_ui_mount::UIWorldViews::new(&world);
            let state = canvas(&world, entity);
            assert!(
                views.tree(&state).is_open_popup(popup),
                "expected the authored picker for native={native} css={css:?} attrs={attrs:?}"
            );
        }
        assert!(world.resource_mut::<WindowMenus>().take_context_requests().is_empty());
    }
}

#[test]
fn reading_native_pickers_leaves_the_other_context_results_of_a_window() {
    let (mut world, _entity) = native_world();
    let other = {
        let menus = world.resource_mut::<WindowMenus>();
        let menu = WindowMenu::new(
            "other",
            "Other",
            vec![WindowMenuEntry::Item(WindowMenuItem::new("custom", "Custom", true))],
        );
        let id = menus
            .open_context(PRIMARY_WINDOW_ID, [10.0, 10.0], menu, false)
            .unwrap();
        assert!(menus.finish_context(PRIMARY_WINDOW_ID, id, Ok(Some("custom".into()))));
        id
    };

    hover_at(&mut world, [10.0, 10.0]);

    let results = world
        .resource_mut::<WindowMenus>()
        .take_context_results(PRIMARY_WINDOW_ID);
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].id, other);
    assert!(matches!(&results[0].result, Ok(Some(command)) if command == "custom"));
}

#[test]
fn a_native_picker_choice_dispatches_to_listeners_in_the_receiving_pass() {
    use acacia_ui_api::{
        UIDispatchOutcome, UIListenerCall, UIListenerCallback, UIListenerHostKind, UIListenerOptions, UIPropertyId,
    };
    use std::sync::{Arc, Mutex};

    struct Observe(Arc<Mutex<Vec<(UIEventId, UIPropertyId)>>>);
    impl UIListenerCallback for Observe {
        fn call(&self, _: &mut World, call: UIListenerCall<'_>, _: &mut UIDispatchOutcome) {
            self.0
                .lock()
                .unwrap()
                .push((call.action.event, call.action.edited().unwrap()));
        }
        fn owner(&self) -> UIListenerHostKind {
            UIListenerHostKind::Engine
        }
    }

    let (mut world, entity) = native_world();
    let select = node_index(&world, entity, "#pick");
    let seen = Arc::new(Mutex::new(Vec::new()));
    with_canvas_mut(&mut world, entity, |world, state| {
        for event_type in ["input", "change"] {
            let options = UIListenerOptions {
                capture: false.into(),
                passive: true.into(),
                once: false.into(),
            };
            let observe = Arc::new(Observe(seen.clone()));
            state
                .add_event_listener(world, state.identify(select), event_type, options, observe)
                .unwrap();
        }
    });

    click_at(&mut world, ON_PICK);
    assert!(seen.lock().unwrap().is_empty());
    let request = world.resource_mut::<WindowMenus>().take_context_requests().remove(0);
    assert!(
        world
            .resource_mut::<WindowMenus>()
            .finish_context(PRIMARY_WINDOW_ID, request.id, Ok(Some("beta".into())))
    );
    hover_at(&mut world, ON_PICK);
    assert_eq!(
        *seen.lock().unwrap(),
        [
            (UIEventId::Input, UIPropertyId::SELECTED_INDEX),
            (UIEventId::Input, UIPropertyId::SELECTED_KEYS),
            (UIEventId::Change, UIPropertyId::SELECTED_INDEX),
            (UIEventId::Change, UIPropertyId::SELECTED_KEYS),
        ]
    );
}
