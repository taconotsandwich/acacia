//! Which controls a `<label>` names in the semantic tree.

use acacia_core::Entity;
use acacia_ecs::World;

use crate::engine::document_from_world;
use crate::test_support::systems::{input_canvas, node_index, semantics};

/// The name each of `ids` has, in order. `None` for a control without one.
fn names<const N: usize>(world: &mut World, canvas: Entity, ids: [&str; N]) -> [Option<String>; N] {
    let tree = semantics(world, canvas);
    ids.map(|id| {
        let node = node_index(world, canvas, &format!("#{id}"));
        let stated = tree.iter().find(|stated| stated.node == node);
        stated.expect("the control is in the tree").name.clone()
    })
}

fn mount(body: &str) -> (World, Entity) {
    let page = format!("<!DOCTYPE html><html><body>{body}</body></html>");
    input_canvas(&page, 400, 400)
}

fn name(text: &str) -> Option<String> {
    Some(text.to_owned())
}

#[test]
fn every_label_of_a_control_names_it_in_document_order() {
    let (mut world, canvas) = mount(
        r#"<label for="a">First</label><label>Around <input id="a" type="checkbox"></label>
        <label for="b">Other</label><input id="b" type="checkbox"><label for="a">Last</label>
        <input id="c" type="checkbox">"#,
    );

    assert_eq!(
        names(&mut world, canvas, ["a", "b", "c"]),
        [name("First Around Last"), name("Other"), None]
    );
}

#[test]
fn a_label_that_does_not_show_names_nothing() {
    let (mut world, canvas) = mount(
        r#"<input id="a" type="checkbox"><label for="a">Shown</label>
        <label for="a" style="display: none">no box</label>
        <div style="display: none"><label for="a">in no box</label></div>
        <label for="a" aria-hidden="true">hidden</label>
        <div aria-hidden="true"><label for="a">in hidden</label></div>
        <details><summary>More</summary><label for="a">in closed details</label></details>
        <acacia-tabs value="one">
          <acacia-tab value="one">One</acacia-tab><acacia-tab value="two">Two</acacia-tab>
          <acacia-tab-panel value="one"><label for="a">chosen tab</label></acacia-tab-panel>
          <acacia-tab-panel value="two"><label for="a">other tab</label></acacia-tab-panel>
        </acacia-tabs>
        <acacia-split-view value="0.25" open="false" style="width: 206px; height: 40px">
          <div><label for="a">collapsed pane</label></div><div><label for="a">open pane</label></div>
        </acacia-split-view>"#,
    );

    assert_eq!(names(&mut world, canvas, ["a"]), [name("Shown chosen tab open pane")]);
}

#[test]
fn a_label_names_the_first_element_with_the_id_it_gives() {
    let (mut world, canvas) = mount(
        r#"<label for="twice">Twice</label>
        <div id="one"><input id="twice" class="first" type="checkbox"></div>
        <div id="two"><input id="twice" class="second" type="checkbox"></div>
        <label for="box">Box</label><div id="box"><input id="in-box" type="checkbox"></div>
        <label for="">Empty <input id="in-empty" type="checkbox"></label>
        <label for="gone">Gone <input id="in-gone" type="checkbox"></label>"#,
    );
    let tree = semantics(&mut world, canvas);
    let stated = |selector: &str| {
        let node = node_index(&world, canvas, selector);
        tree.iter().find(|stated| stated.node == node).unwrap().name.clone()
    };

    assert_eq!(stated(".first"), name("Twice"));
    assert_eq!(stated(".second"), None);
    assert_eq!(stated("#in-box"), None, "a label names no box, nor what the box holds");
    assert_eq!(stated("#in-empty"), None, "an empty `for` names nothing");
    assert_eq!(stated("#in-gone"), None, "`for` counts before what the label holds");
}

#[test]
fn a_label_around_controls_names_the_first_that_can_have_a_label() {
    let (mut world, canvas) = mount(
        r#"<label>Pick <input type="hidden"><span><input id="a" type="checkbox"></span>
        <input id="b" type="checkbox"></label>"#,
    );

    assert_eq!(names(&mut world, canvas, ["a", "b"]), [name("Pick"), None]);
}

#[test]
fn a_label_follows_its_attributes_and_its_text() {
    let (mut world, canvas) = mount(
        r#"<label id="label" for="a">Old</label>
        <input id="a" type="checkbox"><input id="b" type="checkbox">"#,
    );
    let write = |world: &mut World, change: &dyn Fn(&crate::dom::Element<'_, '_>)| {
        let page = document_from_world(world, canvas);
        change(&page.get_element_by_id("label").unwrap());
    };
    assert_eq!(names(&mut world, canvas, ["a", "b"]), [name("Old"), None]);

    write(&mut world, &|label| {
        label.set_attribute("for", "b").unwrap();
    });
    assert_eq!(names(&mut world, canvas, ["a", "b"]), [None, name("Old")]);
    write(&mut world, &|label| {
        label.set_text_content("New").unwrap();
    });
    assert_eq!(names(&mut world, canvas, ["a", "b"]), [None, name("New")]);
    write(&mut world, &|label| {
        label.set_attribute("aria-hidden", "true").unwrap();
    });
    assert_eq!(names(&mut world, canvas, ["a", "b"]), [None, None]);
}
