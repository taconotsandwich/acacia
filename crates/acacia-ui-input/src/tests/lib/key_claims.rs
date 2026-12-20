use super::*;
use crate::test_support::key_claims::*;

#[test]
pub(crate) fn key_claims_are_reported_without_stopping_ui_navigation() {
    crate::test_support::key_claims::key_claims_are_reported_without_stopping_ui_navigation();
}

#[test]
pub(crate) fn bound_key_claims_update_the_gameplay_report() {
    crate::test_support::key_claims::bound_key_claims_update_the_gameplay_report();
}

#[test]
fn unclaimed_keys_keep_the_existing_navigation_and_activation() {
    let html = PAGE.replace("acacia-key-claims=\"*\"", "acacia-key-claims=\"\"");
    for (key, shift, expected) in [
        ("ArrowLeft", false, "#left"),
        ("ArrowRight", false, "#right"),
        ("ArrowUp", false, "#up"),
        ("ArrowDown", false, "#down"),
        ("Tab", false, "#right"),
        ("Tab", true, "#left"),
    ] {
        let (mut world, canvas) = navigation_world(&html);
        let target = node_index(&world, canvas, "#target");
        let element = self::canvas(&world, canvas).identify(target);
        {
            let store = world.resource_mut::<UIDocumentStore>();
            acacia_ui_mount::try_presentation_focus(store.get_mut(canvas).unwrap(), None, canvas, element).unwrap();
        }
        let held = if shift { vec!["ShiftLeft", key] } else { vec![key] };
        hold_keys(&mut world, &held);
        assert_eq!(
            focused(&world, canvas),
            Some(node_index(&world, canvas, expected)),
            "{key}"
        );
    }
    // A button activates as Enter goes down and as Space comes back up.
    for (key, on_release) in [("Enter", false), ("Space", true)] {
        let (mut world, canvas) = navigation_world(&html);
        let target = node_index(&world, canvas, "#target");
        {
            let store = world.resource_mut::<UIDocumentStore>();
            let state = store.get_mut(canvas).unwrap();
            let element = state.identify(target);
            acacia_ui_mount::try_presentation_focus(state, None, canvas, element).unwrap();
        }
        let mut commanded = Vec::new();
        for held in [&[key][..], &[][..]] {
            hold_keys(&mut world, held);
            commanded.push(frame_kinds(&world).contains(&(UIEventId::Command, UIEventPhase::End)));
        }
        assert_eq!(commanded, [!on_release, on_release], "{key}");
    }
}

#[test]
fn aria_keyshortcuts_label_does_not_fire_with_key_claims() {
    let html = PAGE.replace(
        "id=\"right\"",
        "id=\"right\" aria-keyshortcuts=\"Control+S\" command=\"--save\"",
    );
    let (mut world, canvas) = navigation_world(&html);
    let target = node_index(&world, canvas, "#target");
    {
        let store = world.resource_mut::<UIDocumentStore>();
        let state = store.get_mut(canvas).unwrap();
        let element = state.identify(target);
        acacia_ui_mount::try_presentation_focus(state, None, canvas, element).unwrap();
    }
    hold_keys(&mut world, &["ControlLeft", "KeyS"]);
    assert!(addressed(&world, (UIEventId::Command, UIEventPhase::End)).is_empty());
    assert_eq!(focused(&world, canvas), Some(target));
}

/// What the primary window reports its UI claims of the keys: every key, and
/// the keys named one by one.
fn reported_claims(world: &mut World) -> (bool, Vec<String>) {
    if world.get_resource::<acacia_input::InputResource>().is_none() {
        world.insert_resource(acacia_input::InputResource::new());
    }
    publish_ui_context_claims(world);
    let input = world.resource::<acacia_input::InputResource>();
    let name = format!("ui.focus.{}", PRIMARY_WINDOW_ID.0);
    input
        .primary()
        .context_stack
        .iter()
        .find(|ctx| ctx.descriptor.name == name)
        .map_or((false, Vec::new()), |ctx| {
            (ctx.claims_all_keys(), ctx.claimed_keys().to_vec())
        })
}

#[test]
fn the_window_reports_the_keys_its_focused_element_claims() {
    for (claims, expected) in [
        ("*", (true, Vec::new())),
        ("arrowleft Tab", (false, vec!["arrowleft".to_owned(), "Tab".to_owned()])),
        ("Escape *", (true, vec!["Escape".to_owned()])),
    ] {
        let html = PAGE.replace("acacia-key-claims=\"*\"", &format!("acacia-key-claims=\"{claims}\""));
        let (mut world, canvas) = navigation_world(&html);
        hold_keys(&mut world, &[]);
        assert_eq!(
            reported_claims(&mut world),
            (false, Vec::new()),
            "{claims}: nothing is focused, so nothing claims a key"
        );

        let target = node_index(&world, canvas, "#target");
        {
            let store = world.resource_mut::<UIDocumentStore>();
            let state = store.get_mut(canvas).unwrap();
            let element = state.identify(target);
            acacia_ui_mount::try_presentation_focus(state, None, canvas, element).unwrap();
        }
        assert_eq!(reported_claims(&mut world), expected, "{claims}");
    }
}
