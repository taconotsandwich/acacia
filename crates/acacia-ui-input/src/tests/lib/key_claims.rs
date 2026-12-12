use super::*;
use crate::test_support::key_claims::*;

#[test]
pub(crate) fn claimed_keys_reach_the_focused_element_without_ui_navigation() {
    crate::test_support::key_claims::claimed_keys_reach_the_focused_element_without_ui_navigation();
}

#[test]
pub(crate) fn bound_key_claims_toggle_navigation() {
    crate::test_support::key_claims::bound_key_claims_toggle_navigation();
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
            let store = world.resource_mut::<UiDocumentStore>();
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
            let store = world.resource_mut::<UiDocumentStore>();
            let state = store.get_mut(canvas).unwrap();
            let element = state.identify(target);
            acacia_ui_mount::try_presentation_focus(state, None, canvas, element).unwrap();
        }
        let mut commanded = Vec::new();
        for held in [&[key][..], &[][..]] {
            hold_keys(&mut world, held);
            commanded.push(frame_kinds(&world).contains(&(UiEventId::Command, UiEventPhase::End)));
        }
        assert_eq!(commanded, [!on_release, on_release], "{key}");
    }
}

#[test]
fn a_key_claim_only_keeps_the_keys_it_names() {
    let html = PAGE.replace("acacia-key-claims=\"*\"", "acacia-key-claims=\"arrowleft Tab\"");
    let (mut world, canvas) = navigation_world(&html);
    let target = node_index(&world, canvas, "#target");
    {
        let store = world.resource_mut::<UiDocumentStore>();
        let state = store.get_mut(canvas).unwrap();
        let element = state.identify(target);
        acacia_ui_mount::try_presentation_focus(state, None, canvas, element).unwrap();
    }
    for (held, key) in [(&[][..], "ArrowLeft"), (&["ShiftLeft"][..], "Tab")] {
        tap_key(&mut world, held, key);
        assert_eq!(focused(&world, canvas), Some(target), "{key}");
    }
    tap_key(&mut world, &[], "ArrowRight");
    assert_eq!(focused(&world, canvas), Some(node_index(&world, canvas, "#right")));
}

#[test]
fn key_claims_leave_authored_shortcuts_unchanged() {
    let html = PAGE.replace(
        "id=\"right\"",
        "id=\"right\" aria-keyshortcuts=\"Control+S\" command=\"--save\"",
    );
    let (mut world, canvas) = navigation_world(&html);
    let target = node_index(&world, canvas, "#target");
    {
        let store = world.resource_mut::<UiDocumentStore>();
        let state = store.get_mut(canvas).unwrap();
        let element = state.identify(target);
        acacia_ui_mount::try_presentation_focus(state, None, canvas, element).unwrap();
    }
    hold_keys(&mut world, &["ControlLeft", "KeyS"]);
    assert_eq!(
        addressed(&world, (UiEventId::Command, UiEventPhase::End)),
        vec![(canvas, node_index(&world, canvas, "#right"))]
    );
    assert_eq!(focused(&world, canvas), Some(target));
}

/// What the primary window reports its UI claims of the keys: every key, and
/// the keys named one by one.
fn reported_claims(world: &mut World) -> (bool, Vec<String>) {
    publish_ui_context_claims(world);
    let port = world.resource::<UiInputPort>();
    let report = port
        .reports
        .iter()
        .find(|report| report.window == PRIMARY_WINDOW_ID.0)
        .expect("the primary window is reported");
    (report.claims_all_keys, report.claimed_keys.clone())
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
            let store = world.resource_mut::<UiDocumentStore>();
            let state = store.get_mut(canvas).unwrap();
            let element = state.identify(target);
            acacia_ui_mount::try_presentation_focus(state, None, canvas, element).unwrap();
        }
        assert_eq!(reported_claims(&mut world), expected, "{claims}");
    }
}
