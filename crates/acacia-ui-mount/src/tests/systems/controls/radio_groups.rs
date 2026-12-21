//! Which radios one press answers for: the radios of the same name written in
//! the same `<form>`, however far into the document that form was written.

use std::sync::Arc;

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_core::dom::DomTree;

use crate::ecs_dom::UIWorldViews;
use crate::mounted::MountedUIInstance;
use crate::systems::controls::radio;

/// A document that writes an element first and then two forms, each holding a
/// checked and an unchecked radio named `g`. Answers the radios in document
/// order: the first form's two, then the second's.
fn two_forms() -> (World, MountedUIInstance, [Entity; 4]) {
    let mut dom = DomTree::new();
    dom.add_node(dom.root, "div");
    let ids = ["first-on", "first-off", "second-on", "second-off"];
    for pair in ids.chunks(2) {
        let form = dom.add_node(dom.root, "form");
        for &id in pair {
            let node = dom.add_node(form, "input");
            let written = &mut dom.nodes[node as usize];
            written.id = Some(id.to_owned());
            written.attributes.push(("type".to_owned(), "radio".to_owned()));
            written.attributes.push(("name".to_owned(), "g".to_owned()));
            if id.ends_with("-on") {
                written.attributes.push(("checked".to_owned(), "true".to_owned()));
            }
        }
    }
    let mut world = World::new();
    let canvas = world.spawn();
    let state = MountedUIInstance::mount(
        &mut world,
        canvas,
        Arc::new(crate::test_support::from_dom(dom, Vec::new())),
        None,
    );
    let radios = ids.map(|id| {
        state
            .query_selector(&world, &format!("#{id}"))
            .expect("every radio mounts")
    });
    (world, state, radios)
}

#[test]
fn a_radio_groups_with_the_radios_of_its_own_form() {
    let (world, state, [first_on, first_off, second_on, second_off]) = two_forms();
    let views = UIWorldViews::new(&world);
    let view = views.tree(&state);
    assert_eq!(radio::members(view, first_off), [first_on, first_off]);
    assert_eq!(radio::members(view, second_on), [second_on, second_off]);
}

#[test]
fn a_press_unchecks_its_own_form_and_leaves_the_other_alone() {
    let (mut world, mut state, [first_on, first_off, second_on, _]) = two_forms();
    assert_eq!(
        radio::select(&mut world, &mut state, first_off),
        Some((first_off, "on".to_owned()))
    );
    assert!(state.is_checked(&world, first_off));
    assert!(
        !state.is_checked(&world, first_on),
        "the same name in the same form gives way"
    );
    assert!(
        state.is_checked(&world, second_on),
        "the same name in another form is another group"
    );
}

#[test]
fn unchecked_radio_group_enters_at_first_or_last_and_exits_from_focused_member() {
    let mut dom = DomTree::new();
    let before = dom.add_node(dom.root, "button");
    dom.nodes[before as usize].id = Some("before".into());
    for id in ["r1", "r2", "r3"] {
        let node = dom.add_node(dom.root, "input");
        let el = &mut dom.nodes[node as usize];
        el.id = Some(id.into());
        el.attributes.push(("type".into(), "radio".into()));
        el.attributes.push(("name".into(), "choice".into()));
    }
    let after = dom.add_node(dom.root, "button");
    dom.nodes[after as usize].id = Some("after".into());

    let mut world = World::new();
    let canvas = world.spawn();
    let mut state = MountedUIInstance::mount(
        &mut world,
        canvas,
        Arc::new(crate::test_support::from_dom(dom, Vec::new())),
        None,
    );
    let before = state.find_authored_node(&world, "before").unwrap();
    let radios = ["r1", "r2", "r3"].map(|id| state.find_authored_node(&world, id).unwrap());
    let after = state.find_authored_node(&world, "after").unwrap();
    state.focused_node = Some(before);
    assert_eq!(
        crate::systems::focus::order::focus_step(&world, &state, acacia_ui_api::UIFocusDirection::Next),
        Some(radios[0]),
        "Tab enters unchecked radio group at first member"
    );
    state.focused_node = Some(after);
    assert_eq!(
        crate::systems::focus::order::focus_step(&world, &state, acacia_ui_api::UIFocusDirection::Previous),
        Some(radios[2]),
        "Shift+Tab enters unchecked radio group at last member"
    );
    state.focused_node = Some(radios[1]);
    assert_eq!(
        crate::systems::focus::order::focus_step(&world, &state, acacia_ui_api::UIFocusDirection::Next),
        Some(after),
        "Tab exits unchecked radio group from whichever member has focus"
    );
    assert_eq!(
        crate::systems::focus::order::focus_step(&world, &state, acacia_ui_api::UIFocusDirection::Previous),
        Some(before),
        "Shift+Tab exits unchecked radio group cleanly"
    );
}
