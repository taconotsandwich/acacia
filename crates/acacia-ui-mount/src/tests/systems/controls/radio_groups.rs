//! Which radios one press answers for: the radios of the same name written in
//! the same `<form>`, however far into the document that form was written.

use std::sync::Arc;

use crate::dom::DomTree;
use crate::mounted::MountedUiInstance;
use crate::systems::controls::radio;

/// A document that writes an element first and then two forms, each holding a
/// checked and an unchecked radio named `g`. Answers the radios in document
/// order: the first form's two, then the second's.
fn two_forms() -> (MountedUiInstance, [u32; 4]) {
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
    let state = MountedUiInstance::new(Arc::new(crate::test_support::from_dom(dom, Vec::new())), None);
    let radios = ids.map(|id| {
        state
            .dom()
            .query_selector(&format!("#{id}"))
            .expect("every radio mounts")
    });
    (state, radios)
}

#[test]
fn a_radio_groups_with_the_radios_of_its_own_form() {
    let (state, [first_on, first_off, second_on, second_off]) = two_forms();
    assert_eq!(radio::members(state.view(), first_off), [first_on, first_off]);
    assert_eq!(radio::members(state.view(), second_on), [second_on, second_off]);
}

#[test]
fn a_press_unchecks_its_own_form_and_leaves_the_other_alone() {
    let (mut state, [first_on, first_off, second_on, _]) = two_forms();
    assert_eq!(radio::select(&mut state, first_off), Some((first_off, "on".to_owned())));
    assert!(state.is_checked(first_off));
    assert!(!state.is_checked(first_on), "the same name in the same form gives way");
    assert!(
        state.is_checked(second_on),
        "the same name in another form is another group"
    );
}
