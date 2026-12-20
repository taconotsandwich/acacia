// A modal scope up on a host owns its window's keys, so a canvas mounted
// outside it is as far behind it as the host's own elements there: what it
// had focused lets go, its chords answer nothing, and a press on it focuses
// nothing. Once the scope goes away, focus comes back to where it was.

use super::input::{CONTROLS_DOC, ON_FIELD, input_world_of, mount_controls, press, sent, settle};
use super::*;

/// [`HOST_DOC`] whose menu holds an element that takes focus.
fn menu_host() -> String {
    HOST_DOC.replace(
        r#"<div id="menu"></div>"#,
        r#"<div id="menu"><div id="choice" tabindex="0"></div></div>"#,
    )
}

/// [`HOST_DOC`] with a dialog written as a modal scope, holding an element
/// that takes focus, and laid out as a line of nothing at the top.
fn dialog_host() -> String {
    HOST_DOC.replace(
        r#"<div id="hidden"></div>"#,
        r#"<div id="dialog" acacia-focus-scope="modal"><div id="ok" tabindex="0"></div></div><div id="hidden"></div>"#,
    )
}

/// A host of [`menu_host`] with a canvas of [`CONTROLS_DOC`] mounted at its
/// `#panel`.
fn menu_world() -> (World, acacia_core::Entity, acacia_core::Entity) {
    let (mut world, host) = input_world_of(&menu_host());
    let panel = element(&world, host, "panel");
    let child = mount_controls(&mut world, host, panel);
    (world, host, child)
}

/// Mount a canvas of `markup` at `element` of `host`.
fn mount_doc(world: &mut World, host: acacia_core::Entity, element: UIElementId, markup: &str) -> acacia_core::Entity {
    let child = world.spawn();
    world.add_component(child, overlay(loaded(markup), OTHER_WINDOW));
    world.add_component(child, UICanvasMount { host, element });
    settle(world);
    child
}

/// Open the host's `#menu` as a modal popup, and settle what it does to focus.
fn open_host_modal(world: &mut World, host: acacia_core::Entity) -> u32 {
    let menu = node_index(world, host, "#menu");
    world
        .resource_mut::<UIDocumentStore>()
        .get_mut(host)
        .expect("host mounted")
        .open_popup(
            menu,
            UIPopupAnchor::Point([0.0, 0.0]),
            BELOW,
            acacia_ui_mount::UIPopupBehavior::modal(),
        );
    settle(world);
    menu
}

/// Focus the mounted `#field` with a press and type `hi` into it.
fn type_hi(world: &mut World, child: acacia_core::Entity) -> u32 {
    let field = node_index(world, child, "#field");
    press(world, ON_FIELD);
    type_text(world, PRIMARY_WINDOW_ID, "hi");
    assert_eq!(field_text(world, child, field), "hi");
    field
}

#[test]
fn a_host_modal_takes_the_keys_from_a_field_mounted_outside_it() {
    let (mut world, host, child) = menu_world();
    let field = type_hi(&mut world, child);
    open_host_modal(&mut world, host);
    let choice = node_index(&world, host, "#choice");
    assert_eq!(
        (focused(&world, host), focused(&world, child)),
        (Some(choice), None),
        "the modal holds the window's focus, and nothing behind it does"
    );

    type_text(&mut world, PRIMARY_WINDOW_ID, "blocked");
    assert_eq!(field_text(&world, child, field), "hi");
}

#[test]
fn focus_a_host_modal_took_from_a_mounted_field_comes_back_when_it_closes() {
    let (mut world, host, child) = menu_world();
    let field = type_hi(&mut world, child);
    let menu = open_host_modal(&mut world, host);
    assert_eq!(focused(&world, child), None);

    hold_keys(&mut world, &["Escape"]);
    hold_keys(&mut world, &[]);
    assert!(!canvas(&world, host).popups.is_open(menu));
    assert_eq!((focused(&world, host), focused(&world, child)), (None, Some(field)));
    // Focus given back seats no caret, as anywhere else it comes back, so
    // where the key lands is not this test's question; that it lands is.
    type_text(&mut world, PRIMARY_WINDOW_ID, "!");
    let text = field_text(&world, child, field);
    assert!(
        text.len() == 3 && text.contains('!'),
        "the keys reach the field again, got {text:?}"
    );
}

#[test]
fn a_host_modal_keeps_the_keys_of_a_canvas_mounted_outside_it_from_answering() {
    let (mut world, host) = input_world_of(HOST_DOC);
    let panel = element(&world, host, "panel");
    let child = mount_controls(&mut world, host, panel);
    let field = node_index(&world, child, "#field");
    let field_elem = canvas(&world, child).identify(field);
    acacia_ui_mount::try_presentation_focus(
        world.resource_mut::<UIDocumentStore>().get_mut(child).unwrap(),
        None,
        child,
        field_elem,
    )
    .unwrap();
    hold_keys(&mut world, &["KeyS"]);
    assert_eq!(
        sent(&world, (UIEventId::Key, UIEventPhase::Start)),
        vec![(child, field)]
    );
    hold_keys(&mut world, &[]);

    open_host_modal(&mut world, host);
    hold_keys(&mut world, &["KeyS"]);
    assert!(
        !sent(&world, (UIEventId::Key, UIEventPhase::Start))
            .iter()
            .any(|&(c, _)| c == child),
        "a canvas mounted outside a host modal receives no keys"
    );
}

#[test]
fn a_press_on_a_canvas_mounted_outside_a_host_modal_scope_takes_no_focus() {
    let (mut world, host) = input_world_of(&dialog_host());
    let panel = element(&world, host, "panel");
    let child = mount_controls(&mut world, host, panel);
    let ok = node_index(&world, host, "#ok");
    let field = node_index(&world, child, "#field");
    assert_eq!(focused(&world, host), Some(ok));

    assert_eq!(
        press(&mut world, ON_FIELD),
        vec![(child, field)],
        "the press still reaches the mounted field"
    );
    assert_eq!(
        (focused(&world, host), focused(&world, child)),
        (Some(ok), None),
        "the dialog keeps focus"
    );
    type_text(&mut world, PRIMARY_WINDOW_ID, "x");
    assert_eq!(field_text(&world, child, field), "");
}

#[test]
fn a_canvas_mounted_inside_a_host_modal_scope_keeps_the_keys() {
    let markup = HOST_DOC.replace(r#"<div id="panel">"#, r#"<div id="panel" acacia-focus-scope="modal">"#);
    let (mut world, host) = input_world_of(&markup);
    let panel = element(&world, host, "panel");
    let child = mount_controls(&mut world, host, panel);
    let field = type_hi(&mut world, child);
    assert_eq!((focused(&world, host), focused(&world, child)), (None, Some(field)));
}
