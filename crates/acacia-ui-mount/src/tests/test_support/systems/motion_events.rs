//! Transition and animation events: what an element that listens is told
//! about a movement, and that an element no one listens to publishes nothing.

use super::*;
use crate::action_events::UiActionQueueExt;
use acacia_core::Entity;
use acacia_ui_api::{UiActionId, UiPropertyValue, UiPropertyValueData};

/// `#box` moves its opacity half a second after it changes and over a second;
/// `#spin` fades in the same way while it carries `on`. `{outer}` and
/// `{inner}` are the attributes of `#outer` and of both movers.
pub const PAGE: &str = r#"<html><head><style>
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
pub type Heard = (u32, UiEventId, UiEventPhase, u32);

/// Mount the page on a clock at zero and answer `#outer`, `#box` and `#spin`.
pub fn moving(outer: &str, inner: &str) -> (World, Entity, [u32; 3]) {
    let html = PAGE.replace("{outer}", outer).replace("{inner}", inner);
    let (mut world, entity) = input_canvas(&html, 200, 200);
    world.insert_resource(acacia_app::Time::new());
    let nodes = ["#outer", "#box", "#spin"].map(|id| node_index(&world, entity, id));
    (world, entity, nodes)
}

pub fn state(world: &mut World, entity: Entity) -> &mut MountedUiInstance {
    world
        .resource_mut::<UiDocumentStore>()
        .get_mut(entity)
        .expect("the canvas is mounted")
}

/// Run the style and movement passes of a frame `secs` after the last, and
/// answer the movement events it published.
pub fn frame(world: &mut World, secs: f32) -> Vec<Heard> {
    world
        .resource_mut::<acacia_app::Time>()
        .advance_seconds_before_schedule(secs);
    world.resource_mut::<acacia_events::EngineEventQueue>().begin_frame();
    ui_style_resolution_system(world);
    ui_animation_system(world);
    ui_transition_system(world);
    world
        .resource::<acacia_events::EngineEventQueue>()
        .current_frame_ui_actions()
        .iter()
        .filter(|record| matches!(record.event.event, UiEventId::Transition | UiEventId::Animation))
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
pub fn opacity() -> u32 {
    acacia_ui_style::longhand_id("opacity")
        .expect("a canonical longhand")
        .get()
}

/// The subject an animation of `fade` names, derived the way every language
/// surface derives an authored name.
pub fn fade() -> u32 {
    UiActionId::from_name("fade").get()
}

/// Hold opacity at `value` under an immediate style, the way a tween does.
pub fn hold_opacity(world: &mut World, entity: Entity, node: u32, value: f64) {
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

pub fn a_listening_element_hears_its_transition_begin_after_the_delay_and_end() {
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
    assert_eq!(frame(&mut world, 1.0), [], "an ended movement says nothing more");
}

pub fn an_animation_held_past_its_delay_starts_on_the_frame_it_is_let_go() {
    let (mut world, entity, [_, _, spin]) = moving("", r#"data-on="animation""#);
    state(&mut world, entity).write_class_at(spin, "on", true);
    frame(&mut world, 0.1);
    hold_opacity(&mut world, entity, spin, 0.8);
    assert_eq!(frame(&mut world, 0.6), [], "held past its delay");

    let opacity_id = acacia_ui_style::longhand_id("opacity").expect("a canonical longhand");
    state(&mut world, entity)
        .clear_style_at(spin, opacity_id)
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
