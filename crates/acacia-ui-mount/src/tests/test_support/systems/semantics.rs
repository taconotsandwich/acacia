// What a mounted document means to a reader that cannot see it.
//
// The tree is derived from the same mounted state the pointer and keyboard
// paths drive, so these build a real canvas, drive it the ordinary way, and
// then read what the derivation made of it.

use crate::semantics::{UiSemanticNode, UiSemanticRole, UiSemanticTree, UiSemanticValue};

/// The semantic tree of `entity`'s canvas, derived by the ordinary pass.
pub fn semantics(world: &mut World, entity: acacia_core::Entity) -> UiSemanticTree {
    ui_semantics_system(world);
    canvas(world, entity).semantics().clone()
}

/// The one semantic node named `name`.
pub fn named<'a>(tree: &'a UiSemanticTree, name: &str) -> &'a UiSemanticNode {
    tree.iter()
        .find(|node| node.name.as_deref() == Some(name))
        .unwrap_or_else(|| panic!("no semantic node is named {name}"))
}

pub const ROLE_DOC: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#greeting { width: 80px; height: 20px; }
</style></head><body>
<div id="greeting">Hello</div>
<button id="go">Go</button>
<img id="logo" src="logo.png" alt="the logo">
<div id="row"><span id="child">nested</span></div>
</body></html>"#;

pub fn an_author_states_the_meaning_the_engine_cannot_derive() {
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

pub const CONTROL_DOC: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#mute { width: 20px; height: 20px; }
#volume { width: 100px; height: 20px; }
#name { width: 100px; height: 20px; }
#off { width: 40px; height: 20px; }
</style></head><body>
<input id="mute" type="checkbox" accessibility-label="mute">
<input id="volume" type="range" accessibility-label="volume" min="0" max="10" value="4">
<input id="name" accessibility-label="name">
<button id="off" accessibility-label="off" disabled="true">Go</button>
</body></html>"#;

pub fn only_what_the_runtime_can_carry_out_is_offered() {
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

pub fn hidden_elements_are_not_announced_and_a_visible_descendant_returns() {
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
    // nearest ancestor still announced, which is `<body>`.
    let back = named(&tree, "back");
    let root_node = tree.get(tree.root.unwrap()).expect("the root is in the tree");
    let body_id = root_node.children[0];
    assert_eq!(back.parent, Some(body_id));
    assert!(tree
        .get(body_id)
        .expect("body is in the tree")
        .children
        .contains(&back.id));
}
