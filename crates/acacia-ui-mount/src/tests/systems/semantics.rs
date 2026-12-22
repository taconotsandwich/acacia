// What a mounted document means to a reader that cannot see it.
//
// The tree is derived from the same mounted state the pointer and keyboard
// paths drive, so these build a real canvas, drive it the ordinary way, and
// then read what the derivation made of it.

use crate::semantics::UISemanticRole;

#[test]
fn what_an_element_is_decides_the_role_it_reports() {
    let (mut world, entity) = input_canvas(ROLE_DOC, 200, 200);
    let tree = semantics(&mut world, entity);

    // The mounted root is the document, and every other node hangs under it.
    let root = tree.root.expect("a mounted document has a root");
    assert_eq!(
        tree.get(root).map(|node| node.role),
        Some(UISemanticRole::Document)
    );
    assert!(tree.iter().skip(1).all(|node| node.parent.is_some()));

    // An element that carries only text is what a reader announces, whatever
    // its tag; the box that merely arranges other elements is a group.
    let greeting = named(&tree, "Hello");
    assert_eq!(greeting.role, UISemanticRole::Label);
    assert_eq!(greeting.bounds[2], 80.0, "the width layout settled on");
    assert_eq!(greeting.bounds[3], 20.0, "the height layout settled on");

    assert_eq!(named(&tree, "Go").role, UISemanticRole::Button);
    assert_eq!(named(&tree, "the logo").role, UISemanticRole::Image);

    let nested = named(&tree, "nested");
    let row = tree
        .get(nested.parent.expect("the span has a parent"))
        .expect("its parent is in the tree");
    assert_eq!(row.role, UISemanticRole::Group);
    assert_eq!(row.children, vec![nested.id], "children in document order");
}

#[test]
fn identity_is_the_handle_every_other_surface_uses() {
    let (mut world, entity) = input_canvas(ROLE_DOC, 200, 200);
    let tree = semantics(&mut world, entity);
    let handle = canvas(&world, entity)
        .element_handle(&world, "greeting")
        .expect("the document addresses this element");

    let greeting = node_index(&world, entity, "#greeting");
    assert_eq!(named(&tree, "Hello").id, handle);
    assert_eq!(tree.get(handle).map(|node| node.node), Some(greeting));
}

#[test]
pub(super) fn an_author_states_the_meaning_the_engine_cannot_derive() {
    crate::test_support::systems::an_author_states_the_meaning_the_engine_cannot_derive();
}

#[test]
fn a_role_name_the_engine_does_not_publish_leaves_the_derived_one() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
</style></head><body><button role="unknown-role">Go</button></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    let tree = semantics(&mut world, entity);

    assert_eq!(named(&tree, "Go").role, UISemanticRole::Button);
}

#[test]
pub(super) fn only_what_the_runtime_can_carry_out_is_offered() {
    crate::test_support::systems::only_what_the_runtime_can_carry_out_is_offered();
}

#[test]
pub(super) fn hidden_elements_are_not_announced_and_a_visible_descendant_returns() {
    crate::test_support::systems::hidden_elements_are_not_announced_and_a_visible_descendant_returns();
}

#[test]
fn the_tree_is_derived_again_only_when_a_node_says_it_moved() {
    let (mut world, entity) = input_canvas(ROLE_DOC, 200, 200);
    ui_semantics_system(&mut world);
    assert!(
        !canvas(&world, entity).any_dirty(&world, DirtyFlags::SEMANTICS_DIRTY),
        "the pass clears the damage it consumed"
    );

    crate::test_support::systems::with_canvas_mut(&mut world, entity, |world, state| {
        assert!(
            !state.refresh_semantics(world),
            "a settled canvas derives nothing again"
        );

        // A mounted write stales it, whatever else the write costs.
        let greeting = state.find_authored_node(world, "greeting").expect("authored");
        assert_eq!(state.write_text_slot(world, greeting, "Goodbye"), Ok(true));
        assert!(state.any_dirty(world, DirtyFlags::SEMANTICS_DIRTY));
    });

    let tree = semantics(&mut world, entity);
    assert_eq!(named(&tree, "Goodbye").role, UISemanticRole::Label);
}

#[test]
fn headings_links_landmarks_labels_subtree_names_and_aria_states() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
</style></head><body>
<header id="hdr">Top</header>
<nav id="nav">Menu</nav>
<main id="main">
  <h1 id="h1">One</h1>
  <h3 id="h3"><span>Nested</span> Heading</h3>
  <h6 id="h6">Six</h6>
  <a id="lnk" href="/next"><span>Go</span> Next</a>
  <a id="anchor">Plain</a>
  <button id="save">
    <span aria-hidden="true">*</span><span>Save</span>
    <span style="display: none">hidden</span><span>File</span>
  </button>
  <label for="user">Username</label>
  <input id="user" type="text">
  <label><input id="agree" type="checkbox"> <span>Accept</span> Terms</label>
  <input id="pw" type="password" value="secret">
  <label for="pw">Password</label>
  <button id="panel-btn" aria-expanded="false" aria-disabled="true">Panel</button>
  <div id="custom-opt" role="option" aria-selected="true">Opt</div>
  <div id="tri" role="checkbox" aria-checked="mixed">Mixed</div>
  <div id="aria-gone" aria-hidden="true"><button id="aria-gone-child">HiddenChild</button></div>
  <div id="html-gone" hidden><button id="html-gone-child">AttrHiddenChild</button></div>
</main>
<aside id="aside">Side</aside>
<section id="sec">Sec</section>
<footer id="ftr">Foot</footer>
</body></html>"#;
    let (mut world, entity) = input_canvas(doc, 400, 400);
    let tree = semantics(&mut world, entity);

    let by_id = |id: &str| {
        let node = node_index(&world, entity, &format!("#{id}"));
        tree.iter().find(|n| n.node == node)
    };

    assert_eq!(by_id("hdr").unwrap().role, UISemanticRole::Banner);
    assert_eq!(by_id("nav").unwrap().role, UISemanticRole::Navigation);
    assert_eq!(by_id("main").unwrap().role, UISemanticRole::Main);
    assert_eq!(by_id("aside").unwrap().role, UISemanticRole::Complementary);
    assert_eq!(by_id("sec").unwrap().role, UISemanticRole::Region);
    assert_eq!(by_id("ftr").unwrap().role, UISemanticRole::ContentInfo);

    let h1 = by_id("h1").unwrap();
    assert_eq!(h1.role, UISemanticRole::Heading);
    assert_eq!(h1.level, Some(1));
    assert_eq!(h1.name.as_deref(), Some("One"));

    let h3 = by_id("h3").unwrap();
    assert_eq!(h3.role, UISemanticRole::Heading);
    assert_eq!(h3.level, Some(3));
    assert_eq!(h3.name.as_deref(), Some("Nested Heading"));

    let h6 = by_id("h6").unwrap();
    assert_eq!(h6.role, UISemanticRole::Heading);
    assert_eq!(h6.level, Some(6));

    let lnk = by_id("lnk").unwrap();
    assert_eq!(lnk.role, UISemanticRole::Link);
    assert_eq!(lnk.name.as_deref(), Some("Go Next"));
    assert_eq!(by_id("anchor").unwrap().role, UISemanticRole::Label);

    assert_eq!(by_id("save").unwrap().name.as_deref(), Some("Save File"));
    assert_eq!(by_id("user").unwrap().name.as_deref(), Some("Username"));

    let agree = by_id("agree").unwrap();
    assert_eq!(agree.role, UISemanticRole::CheckBox);
    assert_eq!(agree.name.as_deref(), Some("Accept Terms"));

    let pw = by_id("pw").unwrap();
    assert_eq!(pw.name.as_deref(), Some("Password"));

    let panel_btn = by_id("panel-btn").unwrap();
    assert_eq!(panel_btn.state.expanded, Some(false));
    assert!(panel_btn.state.disabled);
    assert!(panel_btn.actions.is_empty());

    let custom_opt = by_id("custom-opt").unwrap();
    assert_eq!(custom_opt.role, UISemanticRole::Option);
    assert!(custom_opt.state.selected);

    let tri = by_id("tri").unwrap();
    assert_eq!(tri.role, UISemanticRole::CheckBox);
    assert!(!tri.state.checked);
    assert!(tri.state.indeterminate);

    assert!(by_id("aria-gone").is_none());
    assert!(by_id("aria-gone-child").is_none());
    assert!(by_id("html-gone").is_none());
    assert!(by_id("html-gone-child").is_none());
}

/// Two bound labels: `held` keeps its size whatever it says, and `wide` is as
/// wide as its text.
const BOUND_LABELS: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#held { width: 80px; height: 20px; overflow: auto; }
#wide { width: max-content; height: 20px; }
</style></head><body>
<div id="held" acacia-bind-text="held">0:01</div>
<div id="wide" acacia-bind-text="wide">0:01</div>
</body></html>"#;

/// [`BOUND_LABELS`] settled under a host that runs a frame only when asked to.
fn bound_labels_on_demand() -> (World, acacia_core::Entity, acacia_app::FrameDemand) {
    let (mut world, entity) = input_canvas(BOUND_LABELS, 200, 200);
    let demand = acacia_app::FrameDemand::new(
        acacia_app::FrameUpdateMode::OnDemand,
        acacia_app::FrameRenderMode::OnDemand,
    );
    world.insert_resource(demand.clone());
    assert!(asks_for_a_frame(&mut world, &demand), "a canvas just mounted is news");
    assert!(!asks_for_a_frame(&mut world, &demand), "a settled canvas asks for nothing");
    (world, entity, demand)
}

/// Run one frame's layout and semantics, and answer whether it left the host
/// asked for another frame.
fn asks_for_a_frame(world: &mut World, demand: &acacia_app::FrameDemand) -> bool {
    demand.take_work();
    ui_style_resolution_system(world);
    ui_layout_system(world);
    ui_text_shaping_system(world);
    ui_semantics_system(world);
    let asked = demand.take_work();
    assert_eq!(asked.update, asked.render, "a frame is an update and what shows it");
    asked.update
}

fn write_label(world: &mut World, entity: acacia_core::Entity, slot: &str, text: &str) {
    crate::test_support::systems::with_canvas_mut(world, entity, |world, state| {
        assert_eq!(
            crate::set_presentation_binding(
                world,
                state,
                acacia_ui_api::UIBindingId::from_name(slot),
                crate::UIBindingValue::text(text.to_owned()),
            ),
            Ok(true)
        );
    });
}

#[test]
fn a_write_that_moves_no_box_asks_for_no_frame() {
    let (mut world, entity, demand) = bound_labels_on_demand();

    for slot in ["held", "wide"] {
        write_label(&mut world, entity, slot, "0:02");
        assert!(
            !asks_for_a_frame(&mut world, &demand),
            "the frame that applied the write to {slot} drew it, and left nothing to read"
        );
        let label = node_index(&world, entity, &format!("#{slot}"));
        assert_eq!(
            crate::dom::ops::text_content(&world, &canvas(&world, entity), label).unwrap(),
            "0:02"
        );
    }
}

#[test]
fn a_write_that_moves_a_box_asks_for_one_frame() {
    let (mut world, entity, demand) = bound_labels_on_demand();
    let wide = node_index(&world, entity, "#wide");
    let before = node_layout(&world, entity, wide);

    write_label(&mut world, entity, "wide", "a good deal longer");
    assert!(
        asks_for_a_frame(&mut world, &demand),
        "a script reads the box layout moved on the next frame"
    );
    assert_ne!(node_layout(&world, entity, wide), before);
    assert!(
        !asks_for_a_frame(&mut world, &demand),
        "the frame asked for moved nothing further"
    );
}

/// The label keeps its box, but its text runs over it, so how far a script
/// can scroll it differs.
#[test]
fn a_write_that_moves_the_text_in_a_box_asks_for_one_frame() {
    let (mut world, entity, demand) = bound_labels_on_demand();
    let held = node_index(&world, entity, "#held");
    let extent = |world: &World| crate::dom::ops::scroll_extent(world, &canvas(world, entity), held).unwrap();
    let (boxed, reach) = (node_layout(&world, entity, held), extent(&world));

    write_label(&mut world, entity, "held", "a good deal longer");
    assert!(asks_for_a_frame(&mut world, &demand));
    assert_eq!(node_layout(&world, entity, held), boxed);
    assert_ne!(extent(&world), reach);
    assert!(!asks_for_a_frame(&mut world, &demand));
}

/// Restoring a snapshot lays the canvas out afresh, which places every box
/// anew: as many as the first layout placed.
#[test]
fn a_box_moved_by_a_layout_built_afresh_asks_for_one_frame() {
    let (mut world, entity, demand) = bound_labels_on_demand();

    write_label(&mut world, entity, "wide", "a good deal longer");
    crate::test_support::systems::with_canvas_mut(&mut world, entity, |world, state| {
        state.rebuild_layout_scaffold(world);
    });
    assert!(asks_for_a_frame(&mut world, &demand));
    assert!(!asks_for_a_frame(&mut world, &demand));
}
