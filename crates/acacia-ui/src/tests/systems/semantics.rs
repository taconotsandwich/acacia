// What a mounted document means to a reader that cannot see it.
//
// The tree is derived from the same mounted state the pointer and keyboard
// paths drive, so these build a real canvas, drive it the ordinary way, and
// then read what the derivation made of it.

use crate::semantics::{UiSemanticNode, UiSemanticRole, UiSemanticTree, UiSemanticValue};

/// The semantic tree of `entity`'s canvas, derived by the ordinary pass.
fn semantics(world: &mut World, entity: acacia_core::Entity) -> UiSemanticTree {
    ui_semantics_system(world);
    canvas(world, entity).semantics().clone()
}

/// The one semantic node named `name`.
fn named<'a>(tree: &'a UiSemanticTree, name: &str) -> &'a UiSemanticNode {
    tree.iter()
        .find(|node| node.name.as_deref() == Some(name))
        .unwrap_or_else(|| panic!("no semantic node is named {name}"))
}

/// Press and release the left button at the centre of `selector`'s box.
fn click(world: &mut World, entity: acacia_core::Entity, selector: &str) {
    let node = node_index(world, entity, selector);
    let rect = canvas(world, entity)
        .layout_rect(node)
        .unwrap_or_else(|| panic!("{selector} should be laid out"));
    let centre = [rect.x + rect.width / 2.0, rect.y + rect.height / 2.0];
    pointer_frame(world, centre, &["LeftButton"]);
    pointer_frame(world, centre, &[] as &[&str]);
}

const ROLE_DOC: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#greeting { width: 80px; height: 20px; }
</style></head><body>
<div id="greeting">Hello</div>
<button id="go">Go</button>
<img id="logo" src="logo.png" alt="the logo">
<div id="row"><span id="child">nested</span></div>
</body></html>"#;

#[test]
fn what_an_element_is_decides_the_role_it_reports() {
    let (mut world, entity) = input_canvas(ROLE_DOC, 200, 200);
    let tree = semantics(&mut world, entity);

    // The mounted root is the document, and every other node hangs under it.
    let root = tree.root.expect("a mounted document has a root");
    assert_eq!(
        tree.get(root).map(|node| node.role),
        Some(UiSemanticRole::Document)
    );
    assert!(tree.iter().skip(1).all(|node| node.parent.is_some()));

    // An element that carries only text is what a reader announces, whatever
    // its tag; the box that merely arranges other elements is a group.
    let greeting = named(&tree, "Hello");
    assert_eq!(greeting.role, UiSemanticRole::Label);
    assert_eq!(greeting.bounds[2], 80.0, "the width layout settled on");
    assert_eq!(greeting.bounds[3], 20.0, "the height layout settled on");

    assert_eq!(named(&tree, "Go").role, UiSemanticRole::Button);
    assert_eq!(named(&tree, "the logo").role, UiSemanticRole::Image);

    let nested = named(&tree, "nested");
    let row = tree
        .get(nested.parent.expect("the span has a parent"))
        .expect("its parent is in the tree");
    assert_eq!(row.role, UiSemanticRole::Group);
    assert_eq!(row.children, vec![nested.id], "children in document order");
}

#[test]
fn identity_is_the_handle_every_other_surface_uses() {
    let (mut world, entity) = input_canvas(ROLE_DOC, 200, 200);
    let tree = semantics(&mut world, entity);
    let handle = canvas(&world, entity)
        .element_handle("greeting")
        .expect("the document addresses this element");

    let greeting = node_index(&world, entity, "#greeting");
    assert_eq!(named(&tree, "Hello").id, handle);
    assert_eq!(tree.get(handle).map(|node| node.node), Some(greeting));
}

#[test]
fn an_author_states_the_meaning_the_engine_cannot_derive() {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#play { width: 40px; height: 20px; }
</style></head><body><div id="play"
     accessibility-role="button"
     accessibility-label="Play"
     accessibility-description="starts the song"
     accessibility-value="ready">x</div></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    let tree = semantics(&mut world, entity);
    let stated = named(&tree, "Play");

    assert_eq!(stated.role, UiSemanticRole::Button);
    assert_eq!(stated.description.as_deref(), Some("starts the song"));
    assert_eq!(stated.value, UiSemanticValue::Text("ready".to_owned()));
    // The stated role decides what may be asked of it.
    assert!(stated.actions.invoke);
}

#[test]
fn a_role_name_the_engine_does_not_publish_leaves_the_derived_one() {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
</style></head><body><button accessibility-role="banner">Go</button></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    let tree = semantics(&mut world, entity);

    assert_eq!(named(&tree, "Go").role, UiSemanticRole::Button);
}

const CONTROL_DOC: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#mute { width: 20px; height: 20px; }
#volume { width: 100px; height: 20px; }
#name { width: 100px; height: 20px; }
#off { width: 40px; height: 20px; }
</style></head><body>
<toggle id="mute" accessibility-label="mute"></toggle>
<slider id="volume" accessibility-label="volume" min="0" max="10" value="4"></slider>
<input id="name" accessibility-label="name">
<button id="off" accessibility-label="off" disabled="true">Go</button>
</body></html>"#;

#[test]
fn control_state_and_value_are_the_mounted_state_input_drives() {
    let (mut world, entity) = input_canvas(CONTROL_DOC, 300, 200);
    let tree = semantics(&mut world, entity);

    let mute = named(&tree, "mute");
    assert_eq!(mute.role, UiSemanticRole::CheckBox);
    assert_eq!(mute.value, UiSemanticValue::Toggle(false));
    assert!(!mute.state.checked);

    let volume = named(&tree, "volume");
    assert_eq!(volume.role, UiSemanticRole::Slider);
    assert_eq!(
        volume.value,
        UiSemanticValue::Number {
            value: 4.0,
            min: 0.0,
            max: 10.0,
        }
    );

    // A text input's text is its value, never its name.
    let name = named(&tree, "name");
    assert_eq!(name.role, UiSemanticRole::TextInput);
    assert_eq!(name.value, UiSemanticValue::Text(String::new()));

    // Clicking the toggle changes mounted state, and the derivation follows it
    // without the document being rewritten.
    click(&mut world, entity, "#mute");
    let tree = semantics(&mut world, entity);
    let mute = named(&tree, "mute");
    assert_eq!(mute.value, UiSemanticValue::Toggle(true));
    assert!(mute.state.checked);
}

#[test]
fn only_what_the_runtime_can_carry_out_is_offered() {
    let (mut world, entity) = input_canvas(CONTROL_DOC, 300, 200);
    let tree = semantics(&mut world, entity);

    let mute = named(&tree, "mute").actions;
    assert!(mute.invoke && !mute.set_value && !mute.set_text);

    let volume = named(&tree, "volume").actions;
    assert!(volume.focus && volume.set_value && !volume.invoke);

    let name = named(&tree, "name").actions;
    assert!(name.focus && name.set_text && !name.set_value);

    // A disabled control says so and offers nothing at all.
    let off = named(&tree, "off");
    assert!(off.state.disabled);
    assert!(off.actions.is_empty());
}

#[test]
fn focus_and_typed_text_are_reported_where_the_ordinary_paths_put_them() {
    let (mut world, entity) = input_canvas(CONTROL_DOC, 300, 200);
    assert_eq!(semantics(&mut world, entity).focus, None);

    let input = node_index(&world, entity, "#name");
    let rect = canvas(&world, entity)
        .layout_rect(input)
        .expect("the input is laid out");
    let centre = [rect.x + rect.width / 2.0, rect.y + rect.height / 2.0];
    pointer_frame(&mut world, centre, &["LeftButton"]);
    type_frame(&mut world, centre, "hi");

    let tree = semantics(&mut world, entity);
    let name = named(&tree, "name");
    assert_eq!(tree.focus, Some(name.id));
    assert!(name.state.focused);
    assert_eq!(name.value, UiSemanticValue::Text("hi".to_owned()));
}

#[test]
fn hidden_elements_are_not_announced_and_a_visible_descendant_returns() {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#gone { display: none; }
#covered { visibility: hidden; }
#revealed { visibility: visible; }
</style></head><body>
<div id="gone"><div id="never">never</div></div>
<div id="covered"><div id="quiet">quiet</div><div id="revealed">back</div></div>
</body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    let tree = semantics(&mut world, entity);

    // `display: none` takes the subtree out of semantics with layout and paint.
    assert!(tree
        .iter()
        .all(|node| node.name.as_deref() != Some("never")));
    // `visibility` inherits, so the covered element and its quiet child are
    // both silent...
    assert!(tree
        .iter()
        .all(|node| node.name.as_deref() != Some("quiet")));
    // ...while the descendant that resolves back to visible reappears under the
    // nearest ancestor still announced, which is the document itself.
    let back = named(&tree, "back");
    assert_eq!(Some(back.parent.expect("a parent")), tree.root);
    assert!(tree
        .get(tree.root.unwrap())
        .expect("the root is in the tree")
        .children
        .contains(&back.id));
}

#[test]
fn the_tree_is_derived_again_only_when_a_node_says_it_moved() {
    let (mut world, entity) = input_canvas(ROLE_DOC, 200, 200);
    ui_semantics_system(&mut world);
    assert!(
        !canvas(&world, entity).any_dirty(DirtyFlags::SEMANTICS_DIRTY),
        "the pass clears the damage it consumed"
    );

    {
        let store = world.resource_mut::<UiDocumentStore>();
        let state = store.get_mut(entity).expect("the canvas is mounted");
        assert!(
            !state.refresh_semantics(),
            "a settled canvas derives nothing again"
        );

        // A mounted write stales it, whatever else the write costs.
        let greeting = state.find_authored_node("greeting").expect("authored");
        assert_eq!(state.write_text_at(greeting, "Goodbye"), Ok(true));
        assert!(state.any_dirty(DirtyFlags::SEMANTICS_DIRTY));
    }

    let tree = semantics(&mut world, entity);
    assert_eq!(named(&tree, "Goodbye").role, UiSemanticRole::Label);
}
