//! Activating by keys fires `click` at the element as HTML's synthetic click
//! does (HTML §6.4.4 and the activation behaviour of each element): a link on
//! Enter, a button on Enter as it goes down or on Space as it comes back up.

use super::*;
use acacia_ui_api::UIPointerButton;

const CLICK: (UIEventId, UIEventPhase) = (UIEventId::Click, UIEventPhase::End);

const PAGE: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; width: 200px; height: 200px; }
button, a, input { display: block; width: 60px; height: 20px; }
</style></head><body>
<button id="button">Go</button><a id="link" href="next.html">Next</a><a id="plain">Plain</a>
<input id="check" type="checkbox"><button id="other">Other</button>
</body></html>"#;

fn focus(world: &mut World, canvas: acacia_core::Entity, selector: &str) -> u32 {
    let node = node_index(world, canvas, selector);
    let store = world.resource_mut::<UIDocumentStore>();
    let state = store.get_mut(canvas).unwrap();
    let element = state.identify(node);
    acacia_ui_mount::try_presentation_focus(state, None, canvas, element).unwrap();
    node
}

fn click_facts(world: &World) -> acacia_ui_api::UIPointerFacts {
    let queue = world.resource::<acacia_events::EngineEventQueue>();
    let actions = queue.current_frame_ui_actions();
    let record = actions
        .iter()
        .find(|record| record.event.what() == CLICK)
        .unwrap_or_else(|| panic!("click expected, got {:?}", frame_kinds(world)));
    match record.event.payload.data() {
        Ok(UIActionPayloadData::Pointer(facts)) => facts,
        other => panic!("click carries pointer facts, got {other:?}"),
    }
}

/// A link takes focus in the sequential order; an `a` without an `href` is
/// no link and does not.
#[test]
fn tab_reaches_a_link_and_passes_an_anchor_without_an_href() {
    let (mut world, canvas) = navigation_world(PAGE);
    let order: Vec<_> = ["#button", "#link", "#check", "#other"]
        .iter()
        .map(|selector| node_index(&world, canvas, selector))
        .collect();
    let mut reached = Vec::new();
    for _ in 0..order.len() {
        tab_key(&mut world);
        reached.push(focused(&world, canvas).unwrap());
    }
    assert_eq!(reached, order);
}

/// Enter activates a link with a synthetic click: no pointer, no button, no
/// position and a click count of 0. Space does not activate a link.
#[test]
fn enter_clicks_a_focused_link_and_space_does_not() {
    let (mut world, canvas) = navigation_world(PAGE);
    let link = focus(&mut world, canvas, "#link");
    hold_keys(&mut world, &["Enter"]);
    assert_eq!(addressed(&world, CLICK), [(canvas, link)]);
    let facts = click_facts(&world);
    assert_eq!(
        (facts.pointer, facts.button, facts.click_count),
        (acacia_ui_api::UIPointerId::NONE, UIPointerButton::None, 0)
    );
    assert_eq!([facts.window_x, facts.window_y], [0.0, 0.0]);
    hold_keys(&mut world, &[]);
    for held in [&["Space"][..], &[][..]] {
        hold_keys(&mut world, held);
        assert!(addressed(&world, CLICK).is_empty(), "{held:?}");
    }
    assert_eq!(focused(&world, canvas), Some(link));
}

/// A button clicks as Enter goes down, and as Space comes back up while it
/// still has focus; a release after focus moved on clicks nothing.
#[test]
fn a_button_clicks_on_enter_down_and_on_space_up() {
    let (mut world, canvas) = navigation_world(PAGE);
    let button = focus(&mut world, canvas, "#button");
    hold_keys(&mut world, &["Enter"]);
    assert_eq!(addressed(&world, CLICK), [(canvas, button)]);
    hold_keys(&mut world, &[]);
    assert!(addressed(&world, CLICK).is_empty());

    hold_keys(&mut world, &["Space"]);
    assert!(addressed(&world, CLICK).is_empty(), "Space down only arms the button");
    hold_keys(&mut world, &[]);
    assert_eq!(addressed(&world, CLICK), [(canvas, button)]);

    hold_keys(&mut world, &["Space"]);
    focus(&mut world, canvas, "#other");
    hold_keys(&mut world, &[]);
    assert!(addressed(&world, CLICK).is_empty(), "focus moved before the release");
    hold_keys(&mut world, &["Space"]);
    hold_keys(&mut world, &[]);
    assert_eq!(
        addressed(&world, CLICK),
        [(canvas, node_index(&world, canvas, "#other"))]
    );
}

/// A checkbox toggled by Space reports `click` ahead of its `change`.
#[test]
fn space_on_a_checkbox_clicks_it_before_it_changes() {
    let (mut world, canvas) = navigation_world(PAGE);
    let check = focus(&mut world, canvas, "#check");
    hold_keys(&mut world, &["Space"]);
    assert_eq!(addressed(&world, CLICK), [(canvas, check)]);
    assert!(self::canvas(&world, canvas).is_checked(check));
    let kinds = frame_kinds(&world);
    let click = kinds.iter().position(|kind| *kind == CLICK).unwrap();
    let change = kinds.iter().position(|kind| kind.0 == UIEventId::Change).unwrap();
    assert!(click < change, "{kinds:?}");
}

/// Releasing an unrelated key while Space is still held must not fire the
/// armed button activation; only Space coming back up clicks it.
#[test]
fn releasing_another_key_does_not_fire_an_armed_space_button() {
    let (mut world, canvas) = navigation_world(PAGE);
    let button = focus(&mut world, canvas, "#button");
    hold_keys(&mut world, &["KeyA", "Space"]);
    assert!(addressed(&world, CLICK).is_empty(), "Space down only arms the button");
    hold_keys(&mut world, &["Space"]);
    assert!(
        addressed(&world, CLICK).is_empty(),
        "releasing another key does not fire the armed Space activation"
    );
    hold_keys(&mut world, &[]);
    assert_eq!(addressed(&world, CLICK), [(canvas, button)]);
}

/// An element that only carries a command activates on Enter without emitting
/// HTML's synthetic `click`.
#[test]
fn command_element_activates_by_keys_without_synthetic_click() {
    const CMD_PAGE: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; width: 200px; height: 200px; }
#cmd { width: 60px; height: 20px; }
</style></head><body><div id="cmd" tabindex="0" command="--run">Run</div></body></html>"#;
    let (mut world, canvas) = navigation_world(CMD_PAGE);
    let cmd = focus(&mut world, canvas, "#cmd");
    hold_keys(&mut world, &["Enter"]);
    assert_eq!(
        addressed(&world, (UIEventId::Command, UIEventPhase::End)),
        [(canvas, cmd)]
    );
    assert!(
        addressed(&world, CLICK).is_empty(),
        "non-control command elements activate without a synthetic click"
    );
}
