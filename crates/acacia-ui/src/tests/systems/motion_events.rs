//! Transition and animation events: what an element that listens is told
//! about a movement, and that an element no one listens to publishes nothing.

use super::*;
use acacia_core::Entity;
use acacia_ui_api::{UiActionId, UiPropertyValue, UiPropertyValueData};

/// `#box` moves its opacity half a second after it changes and over a second;
/// `#spin` fades in the same way while it carries `on`. `{outer}` and
/// `{inner}` are the attributes of `#outer` and of both movers.
const PAGE: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; }
#box, #spin { width: 10px; height: 10px; }
#box { opacity: 1; transition: opacity 1s linear 0.5s; }
#box.dim { opacity: 0; }
#box.faint { opacity: 0.5; }
@keyframes fade { from { opacity: 0; } to { opacity: 1; } }
#spin.on { animation: fade 1s linear 0.5s; }
</style></head><body><div id="outer" {outer}><div id="box" {inner}></div><div id="spin" {inner}></div></div></body></html>"#;

/// One published movement event: where it was delivered, what it reports, and
/// what it names.
type Heard = (u32, UiEventId, UiEventPhase, u32);

/// Mount the page on a clock at zero and answer `#outer`, `#box` and `#spin`.
fn moving(outer: &str, inner: &str) -> (World, Entity, [u32; 3]) {
    let html = PAGE.replace("{outer}", outer).replace("{inner}", inner);
    let (mut world, entity) = input_canvas(&html, 200, 200);
    world.insert_resource(acacia_app::Time::new());
    let nodes = ["#outer", "#box", "#spin"].map(|id| node_index(&world, entity, id));
    (world, entity, nodes)
}

fn state(world: &mut World, entity: Entity) -> &mut MountedUiInstance {
    world
        .resource_mut::<UiDocumentStore>()
        .get_mut(entity)
        .expect("the canvas is mounted")
}

/// Run the style and movement passes of a frame `secs` after the last, and
/// answer the movement events it published.
fn frame(world: &mut World, secs: f32) -> Vec<Heard> {
    world
        .resource_mut::<acacia_app::Time>()
        .advance_seconds_before_schedule(secs);
    world.resource_mut::<UiActionStream>().begin_frame();
    ui_style_resolution_system(world);
    ui_animation_system(world);
    ui_transition_system(world);
    world
        .resource::<UiActionStream>()
        .current_frame_actions()
        .iter()
        .filter(|record| {
            matches!(
                record.event.event,
                UiEventId::Transition | UiEventId::Animation
            )
        })
        .map(|record| {
            (
                record.node,
                record.event.event,
                record.event.phase,
                record.event.subject,
            )
        })
        .collect()
}

/// The subject a transition of opacity names.
fn opacity() -> u32 {
    acacia_ui_style::longhand_id("opacity")
        .expect("a canonical longhand")
        .get()
}

/// The subject an animation of `fade` names, derived the way every language
/// surface derives an authored name.
fn fade() -> u32 {
    UiActionId::from_name("fade").get()
}

/// Hold opacity at `value` under an immediate style, the way a tween does.
fn hold_opacity(world: &mut World, entity: Entity, node: u32, value: f64) {
    let state = state(world, entity);
    let element = state.identify(node);
    let opacity = acacia_ui_style::longhand_id("opacity").expect("a canonical longhand");
    state
        .write_style_now(
            element,
            opacity,
            &UiPropertyValue::new(UiPropertyValueData::Number(value)),
        )
        .expect("opacity takes a number");
}

#[test]
fn a_listening_element_hears_its_transition_begin_after_the_delay_and_end() {
    let (mut world, entity, [_, boxed, _]) = moving("", r#"data-on="transition""#);
    state(&mut world, entity).write_class_at(boxed, "dim", true);

    assert_eq!(frame(&mut world, 0.1), [], "the change waits out its delay");
    assert_eq!(
        frame(&mut world, 0.6),
        [(boxed, UiEventId::Transition, UiEventPhase::Start, opacity())]
    );
    assert_eq!(frame(&mut world, 0.5), [], "still moving");
    assert_eq!(
        frame(&mut world, 0.6),
        [(boxed, UiEventId::Transition, UiEventPhase::End, opacity())]
    );
    assert_eq!(
        frame(&mut world, 1.0),
        [],
        "an ended movement says nothing more"
    );
}

#[test]
fn an_element_no_one_listens_to_publishes_no_movement_events() {
    let (mut world, entity, [_, boxed, spin]) = moving(r#"data-on="click""#, "");
    let mounted = state(&mut world, entity);
    mounted.write_class_at(boxed, "dim", true);
    mounted.write_class_at(spin, "on", true);

    for _ in 0..8 {
        assert_eq!(frame(&mut world, 0.3), []);
        assert!(
            state(&mut world, entity).motion_events.is_empty(),
            "nothing is queued for an element no one hears"
        );
    }
}

#[test]
fn a_listening_ancestor_hears_the_movement_of_an_element_below_it() {
    let (mut world, entity, [outer, boxed, _]) = moving(r#"data-on="transition""#, "");
    state(&mut world, entity).write_class_at(boxed, "dim", true);

    frame(&mut world, 0.1);
    assert_eq!(
        frame(&mut world, 0.6),
        [
            (boxed, UiEventId::Transition, UiEventPhase::Start, opacity()),
            (outer, UiEventId::Transition, UiEventPhase::Start, opacity()),
        ],
        "the element it happened at receives it, and the ancestor a copy"
    );
}

#[test]
fn an_element_that_ends_the_way_up_keeps_its_movement_from_the_ancestor() {
    let (mut world, entity, [_, boxed, _]) =
        moving(r#"data-on="transition""#, r#"data-on-stop="transition""#);
    state(&mut world, entity).write_class_at(boxed, "dim", true);

    for _ in 0..8 {
        assert_eq!(frame(&mut world, 0.3), []);
    }
}

#[test]
fn a_movement_replaced_part_way_is_cancelled_and_the_new_one_begins() {
    let (mut world, entity, [_, boxed, _]) = moving("", r#"data-on="transition""#);
    state(&mut world, entity).write_class_at(boxed, "dim", true);
    frame(&mut world, 0.1);
    frame(&mut world, 0.6);

    let mounted = state(&mut world, entity);
    mounted.write_class_at(boxed, "dim", false);
    mounted.write_class_at(boxed, "faint", true);
    assert_eq!(
        frame(&mut world, 0.1),
        [(
            boxed,
            UiEventId::Transition,
            UiEventPhase::Cancel,
            opacity()
        )]
    );
    assert_eq!(
        frame(&mut world, 0.6),
        [(boxed, UiEventId::Transition, UiEventPhase::Start, opacity())]
    );
}

#[test]
fn a_property_under_an_immediate_style_says_nothing_about_its_movement() {
    let (mut world, entity, [_, boxed, _]) = moving("", r#"data-on="transition""#);
    state(&mut world, entity).write_class_at(boxed, "dim", true);
    frame(&mut world, 0.1);
    assert_eq!(frame(&mut world, 0.6).len(), 1, "the movement began");

    hold_opacity(&mut world, entity, boxed, 0.8);
    for _ in 0..6 {
        assert_eq!(frame(&mut world, 0.3), []);
    }
    assert!(
        state(&mut world, entity).transitions.is_empty(),
        "the movement retired without a word"
    );
}

#[test]
fn a_listening_element_hears_its_animation_begin_and_end_by_name() {
    let (mut world, entity, [_, _, spin]) = moving("", r#"data-on="animation""#);
    state(&mut world, entity).write_class_at(spin, "on", true);

    assert_eq!(frame(&mut world, 0.1), [], "the run waits out its delay");
    assert_eq!(
        frame(&mut world, 0.6),
        [(spin, UiEventId::Animation, UiEventPhase::Start, fade())]
    );
    assert_eq!(frame(&mut world, 0.5), []);
    assert_eq!(
        frame(&mut world, 0.6),
        [(spin, UiEventId::Animation, UiEventPhase::End, fade())]
    );
    assert_eq!(frame(&mut world, 1.0), []);
}

#[test]
fn an_animation_stopped_part_way_is_cancelled() {
    let (mut world, entity, [_, _, spin]) = moving("", r#"data-on="animation""#);
    state(&mut world, entity).write_class_at(spin, "on", true);
    frame(&mut world, 0.1);
    frame(&mut world, 0.6);

    state(&mut world, entity).write_class_at(spin, "on", false);
    assert_eq!(
        frame(&mut world, 0.1),
        [(spin, UiEventId::Animation, UiEventPhase::Cancel, fade())]
    );
    assert_eq!(frame(&mut world, 1.0), []);
}

#[test]
fn an_animation_stopped_before_it_began_says_nothing() {
    let (mut world, entity, [_, _, spin]) = moving("", r#"data-on="animation""#);
    state(&mut world, entity).write_class_at(spin, "on", true);
    frame(&mut world, 0.1);

    state(&mut world, entity).write_class_at(spin, "on", false);
    for _ in 0..4 {
        assert_eq!(frame(&mut world, 0.3), []);
    }
}

#[test]
fn an_animation_whose_every_property_is_immediate_says_nothing() {
    let (mut world, entity, [_, _, spin]) = moving("", r#"data-on="animation""#);
    state(&mut world, entity).write_class_at(spin, "on", true);
    frame(&mut world, 0.1);

    hold_opacity(&mut world, entity, spin, 0.8);
    assert_eq!(frame(&mut world, 0.6), [], "its start is not reported");
    state(&mut world, entity).write_class_at(spin, "on", false);
    assert_eq!(
        frame(&mut world, 0.1),
        [],
        "nor is stopping it a cancellation"
    );
}

#[test]
fn an_animation_held_past_its_delay_starts_on_the_frame_it_is_let_go() {
    let (mut world, entity, [_, _, spin]) = moving("", r#"data-on="animation""#);
    state(&mut world, entity).write_class_at(spin, "on", true);
    frame(&mut world, 0.1);
    hold_opacity(&mut world, entity, spin, 0.8);
    assert_eq!(frame(&mut world, 0.6), [], "held past its delay");

    let opacity = acacia_ui_style::longhand_id("opacity").expect("a canonical longhand");
    state(&mut world, entity)
        .clear_style_at(spin, opacity)
        .expect("opacity is a longhand");
    assert_eq!(
        frame(&mut world, 0.1),
        [(spin, UiEventId::Animation, UiEventPhase::Start, fade())],
        "it starts for a listener once a value of it shows"
    );
    assert_eq!(
        frame(&mut world, 0.8),
        [(spin, UiEventId::Animation, UiEventPhase::End, fade())]
    );
}
