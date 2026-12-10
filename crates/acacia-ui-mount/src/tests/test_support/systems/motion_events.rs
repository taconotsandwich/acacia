//! Transition and animation events: listener routing (`heard`) and
//! `UiPropertyBackend::publish_motion_events` suppression/delivery contracts.

use super::*;
use crate::action_events::UiActionQueueExt;
use acacia_core::Entity;
use acacia_ui_api::motion::{UiPropertyBackend, UiPropertyPort};
use acacia_ui_api::{UiActionId, UiEventKey, UiPropertyValue, UiPropertyValueData};

pub const PAGE: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; }
#box, #spin { width: 10px; height: 10px; }
</style></head><body>
<div id="outer" {outer}>
  <div id="box" {inner}></div>
  <div id="spin" {inner}></div>
</div>
</body></html>"#;

pub type Heard = (u32, UiEventId, UiEventPhase, u32);

pub fn moving(outer: &str, inner: &str) -> (World, Entity, [u32; 3]) {
    let html = PAGE.replace("{outer}", outer).replace("{inner}", inner);
    let (mut world, entity) = input_canvas(&html, 200, 200);
    crate::motion::ensure_property_port(&mut world);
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

pub fn opacity() -> u32 {
    acacia_ui_style::longhand_id("opacity")
        .expect("a canonical longhand")
        .get()
}

pub fn fade() -> u32 {
    UiActionId::from_name("fade").get()
}

pub fn publish_motion(world: &mut World, entity: Entity, node: u32, key: UiEventKey) -> Vec<Heard> {
    world.resource_mut::<acacia_events::EngineEventQueue>().begin_frame();
    let element = state(world, entity).identify(node);
    let backend: &'static dyn UiPropertyBackend = world.resource::<UiPropertyPort>().backend();
    backend.publish_motion_events(world, entity, &[(element, key)]);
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

pub fn listener_delivery_and_suppression() {
    let opacity_id = acacia_ui_style::longhand_id("opacity").expect("a canonical longhand");
    let (mut world, entity, [_, boxed, spin]) = moving("", r#"acacia-on="transitionstart""#);
    assert_eq!(
        publish_motion(
            &mut world,
            entity,
            boxed,
            UiEventKey::transition(opacity_id, UiEventPhase::Start),
        ),
        [(boxed, UiEventId::Transition, UiEventPhase::Start, opacity())]
    );
    assert_eq!(
        publish_motion(
            &mut world,
            entity,
            boxed,
            UiEventKey::transition(opacity_id, UiEventPhase::End),
        ),
        [],
        "listening to transitionstart does not receive transitionend"
    );
    assert_eq!(
        publish_motion(
            &mut world,
            entity,
            spin,
            UiEventKey::animation("fade", UiEventPhase::Start)
        ),
        [],
        "listening to transitionstart does not receive animation events"
    );

    // Stop propagation blocks ancestor listeners for the stopped phase only.
    let (mut world, entity, [outer, boxed, _]) =
        moving(r#"acacia-on="animationstart""#, r#"acacia-on-stop="animationstart""#);
    assert_eq!(
        publish_motion(
            &mut world,
            entity,
            boxed,
            UiEventKey::animation("fade", UiEventPhase::Start)
        ),
        []
    );
    assert_eq!(
        publish_motion(
            &mut world,
            entity,
            outer,
            UiEventKey::animation("fade", UiEventPhase::Start)
        ),
        [(outer, UiEventId::Animation, UiEventPhase::Start, fade())]
    );

    // Immediate style suppresses via backend check.
    let element = state(&mut world, entity).identify(outer);
    state(&mut world, entity)
        .write_style_now(
            element,
            opacity_id,
            &UiPropertyValue::new(UiPropertyValueData::Number(0.8)),
        )
        .unwrap();
    let backend: &'static dyn UiPropertyBackend = world.resource::<UiPropertyPort>().backend();
    assert!(backend.is_immediate_suppressed(
        &world,
        entity,
        element,
        &acacia_ui_api::motion::UiAnimTarget::Longhand(opacity_id),
    ));
}

pub fn an_element_that_names_a_rule_compiles_tracks_through_the_motion_port() {
    use acacia_ui_api::UiElementId;
    use acacia_ui_api::motion::{
        UiAnimTarget, UiCssPropertyWrite, UiKeyframeTrackInput, UiMotionHost, UiMotionPort, UiPropertyPort,
        UiPropertyWriteLayer, UiTransitionCandidate,
    };
    use std::sync::Mutex;

    #[derive(Default)]
    struct Recorded {
        animations: Vec<Vec<UiKeyframeTrackInput>>,
        flushed: Vec<Vec<UiElementId>>,
    }

    struct RecordingHost(&'static Mutex<Recorded>);
    static RECORDED: Mutex<Recorded> = Mutex::new(Recorded {
        animations: Vec::new(),
        flushed: Vec::new(),
    });
    static HOST: RecordingHost = RecordingHost(&RECORDED);

    impl UiMotionHost for RecordingHost {
        fn collect_canvas_transition_elements(&self, _world: &World, _canvas: Entity, out: &mut Vec<UiElementId>) {
            out.clear();
        }
        fn reconcile_element_transitions(
            &self,
            _world: &mut World,
            _canvas: Entity,
            _clock: acacia_core::ClockId,
            _element: UiElementId,
            _reduced_motion: bool,
            _suppressed: &[UiAnimTarget],
            _candidates: &[UiTransitionCandidate],
        ) {
        }
        fn reconcile_element_animations(
            &self,
            _world: &mut World,
            _canvas: Entity,
            _clock: acacia_core::ClockId,
            _element: UiElementId,
            _reduced_motion: bool,
            inputs: &[UiKeyframeTrackInput],
        ) {
            if !inputs.is_empty() {
                self.0.lock().unwrap().animations.push(inputs.to_vec());
            }
        }
        fn flush_restyled_elements(
            &self,
            _world: &mut World,
            _canvas: Entity,
            _clock: acacia_core::ClockId,
            elements: &[UiElementId],
        ) {
            self.0.lock().unwrap().flushed.push(elements.to_vec());
        }
        fn sync_canvas_clock(&self, _world: &mut World, _canvas: Entity, _clock: acacia_core::ClockId) {}
        fn clear_canvas(&self, _world: &mut World, _canvas: Entity) {}
        fn prune_element(&self, _world: &mut World, _canvas: Entity, _element: UiElementId) {}
        fn has_moving_tracks(&self, _world: &World, _canvas: Entity) -> bool {
            false
        }
        fn set_timeline_override(
            &self,
            _world: &mut World,
            _canvas: Entity,
            _element: UiElementId,
            _target: &UiAnimTarget,
            _active: bool,
        ) {
        }
    }

    *RECORDED.lock().unwrap() = Default::default();
    let doc = crate::test_support::document(
        r#"<html><head><style>
        @keyframes fade { from { opacity: 0; } to { opacity: 1; } }
        #box { opacity: 1; animation: fade 1s linear; }
        </style></head><body><div id="box"></div></body></html>"#,
    );
    let mut world = World::new();
    let entity = world.spawn();
    let mut store = UiDocumentStore::new();
    store.insert(entity, build_test_state(&doc, None));
    world.insert_resource(store);
    world.insert_resource(UiMotionPort::new(&HOST));
    ui_style_resolution_system(&mut world);

    let rec = RECORDED.lock().unwrap();
    assert_eq!(rec.animations.len(), 1);
    assert_eq!(rec.animations[0][0].name, "fade");
    assert_eq!(
        rec.animations[0][0].tracks[0].target.longhand().map(|id| id.get()),
        Some(opacity())
    );
    assert_eq!(
        rec.animations[0][0].tracks[0].baseline,
        Some(acacia_value::Value::Float(1.0))
    );
    drop(rec);

    let box_el = state(&mut world, entity).element_handle("box").unwrap();
    let idx = state(&mut world, entity).resolve(box_el).unwrap();
    let backend = world.resource::<UiPropertyPort>().backend();
    backend.apply_track_writes(
        &mut world,
        entity,
        &[UiCssPropertyWrite {
            element: box_el,
            target: UiAnimTarget::Longhand(acacia_ui_api::UiPropertyId::new(opacity())),
            layer: UiPropertyWriteLayer::CssAnimation,
            value: Some(acacia_value::Value::Float(0.25)),
            moving: true,
            damage: false,
        }],
        &[],
    );
    assert_eq!(state(&mut world, entity).style(idx).opacity, 0.25);
    assert_eq!(
        state(&mut world, entity).compositor_opacity.get(&idx).copied(),
        Some(0.25)
    );
}
