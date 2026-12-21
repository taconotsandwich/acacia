//! Transition and animation events: listener routing (`heard`) and
//! `UIPropertyBackend::publish_motion_events` suppression/delivery contracts.

use super::*;
use crate::action_events::UIActionQueueExt;
use acacia_core::Entity;
use acacia_ui_api::motion::{UIPropertyBackend, UIPropertyPort};
use acacia_ui_api::{UIActionId, UIEventKey};

pub const PAGE: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; }
#box, #spin { width: 10px; height: 10px; }
</style></head><body>
<div id="outer">
  <div id="box"></div>
  <div id="spin"></div>
</div>
</body></html>"#;

pub type Heard = (Entity, UIEventId, UIEventPhase, u32);

pub fn moving(_outer: &str, _inner: &str) -> (World, Entity, [Entity; 3]) {
    let (mut world, entity) = input_canvas(PAGE, 200, 200);
    crate::motion::ensure_property_port(&mut world);
    world.insert_resource(acacia_app::Time::new());
    let nodes = ["#outer", "#box", "#spin"].map(|id| node_index(&world, entity, id));
    (world, entity, nodes)
}

pub fn state(world: &mut World, entity: Entity) -> &mut MountedUIInstance {
    world
        .resource_mut::<UIDocumentStore>()
        .get_mut(entity)
        .expect("the canvas is mounted")
}

pub fn opacity() -> u32 {
    acacia_ui_style::longhand_id("opacity")
        .expect("a canonical longhand")
        .value()
}

pub fn fade() -> u32 {
    UIActionId::from_name("fade").value()
}

pub fn publish_motion(world: &mut World, entity: Entity, node: Entity, key: UIEventKey) -> Vec<Heard> {
    world.resource_mut::<acacia_events::EngineEventQueue>().begin_frame();
    let element = state(world, entity).identify(node);
    let backend: &'static dyn UIPropertyBackend = world.resource::<UIPropertyPort>().backend();
    backend.publish_motion_events(world, entity, &[(element, key)]);
    world
        .resource::<acacia_events::EngineEventQueue>()
        .current_frame_ui_actions()
        .iter()
        .filter(|record| matches!(record.event.event, UIEventId::Transition | UIEventId::Animation))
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
    use std::sync::{Arc, Mutex};

    struct MotionRecorder {
        received: Arc<Mutex<Vec<Entity>>>,
        node: Entity,
        stop: bool,
    }

    impl acacia_ui_api::UIListenerCallback for MotionRecorder {
        fn call(
            &self,
            _world: &mut World,
            _call: acacia_ui_api::UIListenerCall<'_>,
            outcome: &mut acacia_ui_api::UIDispatchOutcome,
        ) {
            self.received.lock().unwrap().push(self.node);
            if self.stop {
                outcome.propagation_stopped = true;
            }
        }
        fn owner(&self) -> acacia_ui_api::UIListenerHostKind {
            acacia_ui_api::UIListenerHostKind::Engine
        }
    }

    let opacity_id = acacia_ui_style::longhand_id("opacity").expect("a canonical longhand");
    let (mut world, entity, [_, boxed, spin]) = moving("", "");
    let received: Arc<Mutex<Vec<Entity>>> = Arc::default();
    for node in [boxed, spin] {
        with_canvas_mut(&mut world, entity, |world, st| {
            let el = st.identify(node);
            st.add_event_listener(
                world,
                el,
                "transitionstart",
                acacia_ui_api::UIListenerOptions {
                    capture: false.into(),
                    passive: false.into(),
                    once: false.into(),
                },
                Arc::new(MotionRecorder {
                    received: Arc::clone(&received),
                    node,
                    stop: false,
                }),
            )
            .unwrap();
        });
    }
    assert_eq!(
        publish_motion(
            &mut world,
            entity,
            boxed,
            UIEventKey::transition(opacity_id, UIEventPhase::Start),
        ),
        [(boxed, UIEventId::Transition, UIEventPhase::Start, opacity())]
    );
    assert_eq!(*received.lock().unwrap(), [boxed]);
    assert_eq!(
        publish_motion(
            &mut world,
            entity,
            boxed,
            UIEventKey::transition(opacity_id, UIEventPhase::End),
        ),
        [],
        "listening to transitionstart does not receive transitionend"
    );
    assert_eq!(
        publish_motion(
            &mut world,
            entity,
            spin,
            UIEventKey::animation("fade", UIEventPhase::Start)
        ),
        [],
        "listening to transitionstart does not receive animation events"
    );

    // Stop propagation blocks ancestor listeners for the stopped phase only.
    let (mut world, entity, [outer, boxed, _]) = moving("", "");
    let received: Arc<Mutex<Vec<Entity>>> = Arc::default();
    with_canvas_mut(&mut world, entity, |world, st| {
        let outer_el = st.identify(outer);
        let box_el = st.identify(boxed);
        st.add_event_listener(
            world,
            outer_el,
            "animationstart",
            acacia_ui_api::UIListenerOptions {
                capture: false.into(),
                passive: false.into(),
                once: false.into(),
            },
            Arc::new(MotionRecorder {
                received: Arc::clone(&received),
                node: outer,
                stop: false,
            }),
        )
        .unwrap();
        st.add_event_listener(
            world,
            box_el,
            "animationstart",
            acacia_ui_api::UIListenerOptions {
                capture: false.into(),
                passive: false.into(),
                once: false.into(),
            },
            Arc::new(MotionRecorder {
                received: Arc::clone(&received),
                node: boxed,
                stop: true,
            }),
        )
        .unwrap();
    });
    assert_eq!(
        publish_motion(
            &mut world,
            entity,
            boxed,
            UIEventKey::animation("fade", UIEventPhase::Start)
        ),
        [(boxed, UIEventId::Animation, UIEventPhase::Start, fade())]
    );
    assert_eq!(*received.lock().unwrap(), [boxed]);
    received.lock().unwrap().clear();
    assert_eq!(
        publish_motion(
            &mut world,
            entity,
            outer,
            UIEventKey::animation("fade", UIEventPhase::Start)
        ),
        [(outer, UIEventId::Animation, UIEventPhase::Start, fade())]
    );
    assert_eq!(*received.lock().unwrap(), [outer]);
}

pub fn an_element_that_names_a_rule_compiles_tracks_through_the_motion_port() {
    use acacia_ui_api::UIElementId;
    use acacia_ui_api::motion::{
        UIAnimTarget, UICssPropertyWrite, UIKeyframeTrackInput, UIMotionHost, UIMotionPort, UIPropertyPort,
        UIPropertyWriteLayer, UITransitionCandidate,
    };
    use std::sync::Mutex;

    #[derive(Default)]
    struct Recorded {
        animations: Vec<Vec<UIKeyframeTrackInput>>,
        flushed: Vec<Vec<UIElementId>>,
    }

    struct RecordingHost(&'static Mutex<Recorded>);
    static RECORDED: Mutex<Recorded> = Mutex::new(Recorded {
        animations: Vec::new(),
        flushed: Vec::new(),
    });
    static HOST: RecordingHost = RecordingHost(&RECORDED);

    impl UIMotionHost for RecordingHost {
        fn collect_canvas_transition_elements(&self, _world: &World, _canvas: Entity, out: &mut Vec<UIElementId>) {
            out.clear();
        }
        fn reconcile_element_transitions(
            &self,
            _world: &mut World,
            _canvas: Entity,
            _clock: acacia_core::ClockId,
            _element: UIElementId,
            _reduced_motion: bool,
            _candidates: &[UITransitionCandidate],
        ) {
        }
        fn reconcile_element_animations(
            &self,
            _world: &mut World,
            _canvas: Entity,
            _clock: acacia_core::ClockId,
            _element: UIElementId,
            _reduced_motion: bool,
            inputs: &[UIKeyframeTrackInput],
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
            elements: &[UIElementId],
        ) {
            self.0.lock().unwrap().flushed.push(elements.to_vec());
        }
        fn sync_canvas_clock(&self, _world: &mut World, _canvas: Entity, _clock: acacia_core::ClockId) {}
        fn clear_canvas(&self, _world: &mut World, _canvas: Entity) {}
        fn prune_element(&self, _world: &mut World, _canvas: Entity, _element: UIElementId) {}
        fn has_moving_tracks(&self, _world: &World, _canvas: Entity) -> bool {
            false
        }
    }

    *RECORDED.lock().unwrap() = Default::default();
    let doc = crate::test_support::document(
        r#"<!DOCTYPE html><html><head><style>
        @keyframes fade { from { opacity: 0; } to { opacity: 1; } }
        #box { opacity: 1; animation: fade 1s linear; }
        </style></head><body><div id="box"></div></body></html>"#,
    );
    let mut world = World::new();
    let entity = world.spawn();
    let mut store = UIDocumentStore::new();
    store.insert(entity, build_test_state_on(&mut world, entity, &doc, None));
    world.insert_resource(store);
    world.insert_resource(UIMotionPort::new(&HOST));
    ui_style_resolution_system(&mut world);

    let rec = RECORDED.lock().unwrap();
    assert_eq!(rec.animations.len(), 1);
    assert_eq!(rec.animations[0][0].name, "fade");
    assert_eq!(
        rec.animations[0][0].tracks[0].target.longhand().map(|id| id.value()),
        Some(opacity())
    );
    assert_eq!(
        rec.animations[0][0].tracks[0].baseline,
        Some(acacia_value::Value::Float(1.0))
    );
    drop(rec);

    let (box_el, idx) = {
        let st = canvas(&world, entity);
        let box_el = st.element_handle(&world, "box").unwrap();
        let idx = st.resolve(&world, box_el).unwrap();
        (box_el, idx)
    };
    let backend = world.resource::<UIPropertyPort>().backend();
    backend.apply_track_writes(
        &mut world,
        entity,
        &[UICssPropertyWrite {
            element: box_el,
            target: UIAnimTarget::Longhand(acacia_ui_api::UIPropertyId::new(opacity())),
            layer: UIPropertyWriteLayer::CssAnimation,
            value: Some(acacia_value::Value::Float(0.25)),
            moving: true,
            damage: false,
        }],
        &[],
    );
    assert_eq!(canvas(&world, entity).style(&world, idx).opacity, 0.25);
    assert_eq!(
        world
            .get::<crate::components::UIComputedStyle>(idx)
            .and_then(|s| s.compositor_opacity),
        Some(0.25)
    );
}
