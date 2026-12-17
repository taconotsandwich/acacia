use std::sync::{Arc, Mutex};

use acacia_ecs::World;
use acacia_events::EngineEventQueue;
use acacia_ui_api::audio_cue::{AudioCueSource, UIAudioCuePlayer, UIAudioCuePort, UIAudioCueRequest};
use acacia_ui_api::{
    UIActionModifiers, UIActionPayloadData, UIBool, UICommandId, UICommandListener, UIDispatchOutcome, UIEventId,
    UIEventPhase, UIListenerCall, UIListenerHost, UIListenerHostKind, UIListenerHosts, UIListenerId, UIListenerOptions,
    UIPointerButton, UIPointerButtons, UIPointerFacts, UIPointerId, UIPointerType, UIUnitScalar,
};
use acacia_ui_style::PseudoState;
use acacia_window::PRIMARY_WINDOW_ID;

use super::*;
use crate::action_events::UIActionSource;
use crate::action_events::dispatch::dispatch_next;
use crate::audio_cue::ui_audio_cue_system;
use crate::systems::push_ui_event;

type RecordedCue = (u32, UIEventId, UIEventPhase, AudioCueSource, f32);

#[derive(Clone, Default)]
struct CueProbe {
    calls: Arc<Mutex<Vec<RecordedCue>>>,
}

impl UIAudioCuePort for CueProbe {
    fn play(&mut self, _world: &World, request: UIAudioCueRequest<'_>) {
        self.calls.lock().unwrap().push((
            request.node,
            request.event,
            request.phase,
            request.source.clone(),
            request.volume,
        ));
    }
}

impl CueProbe {
    fn take(&self) -> Vec<RecordedCue> {
        std::mem::take(&mut *self.calls.lock().unwrap())
    }
}

fn push_event(world: &mut World, entity: acacia_core::Entity, node: u32, event: UIEventId, phase: UIEventPhase) {
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(entity).unwrap();
    let source = UIActionSource::new(state, node);
    let mut queue = world.resources().borrow_mut::<EngineEventQueue>().unwrap();
    let mut sink = crate::action_events::UIActionSink::new(&mut queue);
    push_ui_event(
        state,
        Some(&mut sink),
        entity,
        source,
        PRIMARY_WINDOW_ID,
        event.at(phase),
        UIActionModifiers::EMPTY,
        UIActionPayloadData::Pointer(UIPointerFacts {
            pointer: UIPointerId::new(1),
            pointer_type: UIPointerType::Mouse,
            button: UIPointerButton::Primary,
            buttons: UIPointerButtons::EMPTY,
            window_x: 0.0,
            window_y: 0.0,
            delta_x: 0.0,
            delta_y: 0.0,
            pressure: UIUnitScalar::ZERO,
            click_count: 1,
        }),
    );
}

#[test]
fn dispatches_css_hover_click_and_inherited_volume_through_port() {
    let html = r#"<html><head><style>
        #group { -acacia-audio-cue-volume: 0.5; }
        #btn { -acacia-audio-cue-click: url("sfx/click.wav") 0.4; }
        #btn:hover { -acacia-audio-cue-pointerenter: url("sfx/hover.wav") 0.8; }
        #muted { -acacia-audio-cue-volume: 0; -acacia-audio-cue-click: url("sfx/silent.wav"); }
    </style></head><body>
        <div id="group">
            <button id="btn"><span>Label</span></button>
            <button id="muted">Muted</button>
        </div>
    </body></html>"#;
    let (mut world, entity) = input_canvas(html, 200, 200);
    let btn = node_index(&world, entity, "#btn");
    let span = world.resource::<UIDocumentStore>().get(entity).unwrap().dom().nodes[btn as usize]
        .children
        .iter()
        .copied()
        .find(|&c| {
            matches!(
                world.resource::<UIDocumentStore>().get(entity).unwrap().dom().nodes[c as usize].kind,
                acacia_ui_core::DomNodeKind::Element
            )
        })
        .unwrap();
    let muted = node_index(&world, entity, "#muted");

    let probe = CueProbe::default();
    world.insert_resource(UIAudioCuePlayer::with_port(probe.clone()));

    // Frame 1: Mount event had no matching cue, and cursor advances past Mount::Start.
    ui_audio_cue_system(&mut world);
    assert!(probe.take().is_empty());

    // Frame 2: Set :hover + push Hover::Start on btn, and Click::End on child <span> (bubbles to btn).
    world.resource_mut::<EngineEventQueue>().begin_frame();
    {
        let mounted = state_mut(&mut world, entity);
        let mut node = mounted.live_node_mut(btn).unwrap();
        let next = node.state().pseudo_state | PseudoState::HOVER;
        node.set_pseudo_state(next);
        node.mark_dirty(acacia_ui_layout::DirtyFlags::STYLE_DIRTY);
    }
    ui_style_resolution_system(&mut world);
    push_event(&mut world, entity, btn, UIEventId::Hover, UIEventPhase::Start);
    push_event(&mut world, entity, span, UIEventId::Click, UIEventPhase::End);
    push_event(&mut world, entity, muted, UIEventId::Click, UIEventPhase::End);
    ui_audio_cue_system(&mut world);

    let calls = probe.take();
    assert_eq!(calls.len(), 2, "muted zero-volume cue must not dispatch");
    assert_eq!(calls[0].0, btn);
    assert_eq!(calls[0].1, UIEventId::Hover);
    assert_eq!(calls[0].2, UIEventPhase::Start);
    assert_eq!(calls[0].3, AudioCueSource::Url("sfx/hover.wav".into()));
    assert!((calls[0].4 - 0.4).abs() < 1e-6);

    assert_eq!(calls[1].0, btn);
    assert_eq!(calls[1].1, UIEventId::Click);
    assert_eq!(calls[1].2, UIEventPhase::End);
    assert_eq!(calls[1].3, AudioCueSource::Url("sfx/click.wav".into()));
    assert!((calls[1].4 - 0.2).abs() < 1e-6);

    // Frame 3: Re-running system without new events replays nothing.
    ui_audio_cue_system(&mut world);
    assert!(probe.take().is_empty());
}

struct QuietHost;

impl UIListenerHost for QuietHost {
    fn dispatch(&self, _world: &mut World, _calls: &[UIListenerCall<'_>], _outcome: &mut UIDispatchOutcome) {}

    fn remove(&self, _world: &mut World, _listener: UIListenerId) {}
}

#[test]
fn an_event_a_listener_hears_plays_its_cue_once_at_dispatch() {
    let html = r#"<html><head><style>
        #btn { -acacia-audio-cue-click: url("sfx/click.wav"); }
    </style></head><body><button id="btn">OK</button></body></html>"#;
    let (mut world, entity) = input_canvas(html, 200, 200);
    let btn = node_index(&world, entity, "#btn");
    let mut hosts = UIListenerHosts::default();
    hosts.set(UIListenerHostKind::Rust, QuietHost);
    world.insert_resource(hosts);
    let element = state_mut(&mut world, entity).identify(btn);
    state_mut(&mut world, entity)
        .add_event_listener(UICommandListener {
            command: UICommandId::new(1),
            element,
            listener: UIListenerId::default(),
            event: UIEventId::Click,
            phase: UIEventPhase::End,
            host: UIListenerHostKind::Rust,
            options: UIListenerOptions {
                capture: UIBool::new(false),
                passive: UIBool::new(false),
                once: UIBool::new(false),
            },
        })
        .unwrap();
    let probe = CueProbe::default();
    world.insert_resource(UIAudioCuePlayer::with_port(probe.clone()));

    push_event(&mut world, entity, btn, UIEventId::Click, UIEventPhase::End);
    ui_audio_cue_system(&mut world);
    assert!(probe.take().is_empty(), "a queued event has not reached its target yet");

    while dispatch_next(&mut world).is_some() {}
    ui_audio_cue_system(&mut world);
    let calls = probe.take();
    assert_eq!(calls.len(), 1, "{calls:?}");
    assert_eq!(calls[0].0, btn);
    assert_eq!(calls[0].3, AudioCueSource::Url("sfx/click.wav".into()));
}

#[test]
fn inline_style_cues_and_no_port_noop() {
    let html = r#"<html><body>
        <div id="wrap" acacia-on="click">
            <button id="btn" style='-acacia-audio-cue-pointerenter: url("sfx/h.wav");
                -acacia-audio-cue-click: url("sfx/c.wav") 0.6; -acacia-audio-cue-volume: 0.5;'>OK</button>
        </div>
    </body></html>"#;
    let (mut world, entity) = input_canvas(html, 200, 200);
    let btn = node_index(&world, entity, "#btn");

    // No port attached: graceful no-op that still consumes the event.
    world.insert_resource(UIAudioCuePlayer::new());
    world.resource_mut::<EngineEventQueue>().begin_frame();
    push_event(&mut world, entity, btn, UIEventId::Click, UIEventPhase::End);
    ui_audio_cue_system(&mut world);

    // Attach port on next frame: old event is NOT replayed, new event plays once (listener copy ignored).
    let probe = CueProbe::default();
    world.resource_mut::<UIAudioCuePlayer>().set_port(probe.clone());
    ui_audio_cue_system(&mut world);
    assert!(probe.take().is_empty());

    world.resource_mut::<EngineEventQueue>().begin_frame();
    push_event(&mut world, entity, btn, UIEventId::Hover, UIEventPhase::Start);
    push_event(&mut world, entity, btn, UIEventId::Click, UIEventPhase::End);
    ui_audio_cue_system(&mut world);

    let calls = probe.take();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0],
        (
            btn,
            UIEventId::Hover,
            UIEventPhase::Start,
            AudioCueSource::Url("sfx/h.wav".into()),
            0.5
        )
    );
    assert_eq!(calls[1].1, UIEventId::Click);
    assert!((calls[1].4 - 0.3).abs() < 1e-6);
}

#[test]
fn transition_and_animation_cues_fire_without_data_on() {
    use crate::action_events::UIActionQueueExt;
    use acacia_ui_api::UIEventKey;
    use acacia_ui_api::motion::{UIPropertyBackend, UIPropertyPort};

    let html = r#"<html><head><style>
        #box {
            width: 10px;
            height: 10px;
            opacity: 1;
            transition: opacity 1s linear;
            -acacia-audio-cue-transitionstart: url("sfx/t_start.wav");
            -acacia-audio-cue-transitionend: url("sfx/t_end.wav");
        }
        #box.dim { opacity: 0; }
        @keyframes fade { from { opacity: 0; } to { opacity: 1; } }
        #spin.on {
            animation: fade 1s linear;
            -acacia-audio-cue-animationstart: url("sfx/a_start.wav");
            -acacia-audio-cue-animationend: url("sfx/a_end.wav");
        }
    </style></head><body>
        <div id="box"></div>
        <div id="spin"></div>
        <div id="inline" style='-acacia-audio-cue-animationcancel: url("sfx/a_cancel.wav")'></div>
        <div id="plain"></div>
    </body></html>"#;
    let (mut world, entity) = input_canvas(html, 200, 200);
    crate::motion::ensure_property_port(&mut world);
    let probe = CueProbe::default();
    world.insert_resource(UIAudioCuePlayer::with_port(probe.clone()));

    let boxed = node_index(&world, entity, "#box");
    let spin = node_index(&world, entity, "#spin");
    let attr = node_index(&world, entity, "#inline");
    let plain = node_index(&world, entity, "#plain");
    let box_el = state_mut(&mut world, entity).identify(boxed);
    let spin_el = state_mut(&mut world, entity).identify(spin);
    let attr_el = state_mut(&mut world, entity).identify(attr);
    let plain_el = state_mut(&mut world, entity).identify(plain);
    let opacity_id = acacia_ui_style::longhand_id("opacity").expect("canonical longhand");

    ui_audio_cue_system(&mut world);
    probe.take();

    state_mut(&mut world, entity)
        .live_node_mut(boxed)
        .unwrap()
        .write_class("dim", true);
    state_mut(&mut world, entity)
        .live_node_mut(spin)
        .unwrap()
        .write_class("on", true);

    world.resource_mut::<EngineEventQueue>().begin_frame();
    ui_style_resolution_system(&mut world);
    let backend: &'static dyn UIPropertyBackend = world.resource::<UIPropertyPort>().backend();
    backend.publish_motion_events(
        &mut world,
        entity,
        &[
            (box_el, UIEventKey::transition(opacity_id, UIEventPhase::Start)),
            (spin_el, UIEventKey::animation("fade", UIEventPhase::Start)),
            (plain_el, UIEventKey::transition(opacity_id, UIEventPhase::Start)),
            (plain_el, UIEventKey::animation("fade", UIEventPhase::Start)),
        ],
    );
    assert!(
        world
            .resource::<EngineEventQueue>()
            .current_frame_ui_actions()
            .iter()
            .all(|record| record.node != plain),
        "elements with neither listeners nor audio cues must stay suppressed"
    );
    ui_audio_cue_system(&mut world);
    let started = probe.take();
    assert_eq!(started.len(), 2, "{started:?}");
    assert!(
        started
            .iter()
            .any(|c| c.0 == boxed && c.1 == UIEventId::Transition && c.2 == UIEventPhase::Start)
    );
    assert!(
        started
            .iter()
            .any(|c| c.0 == spin && c.1 == UIEventId::Animation && c.2 == UIEventPhase::Start)
    );

    world.resource_mut::<EngineEventQueue>().begin_frame();
    backend.publish_motion_events(
        &mut world,
        entity,
        &[
            (box_el, UIEventKey::transition(opacity_id, UIEventPhase::End)),
            (spin_el, UIEventKey::animation("fade", UIEventPhase::End)),
            (attr_el, UIEventKey::animation("fade", UIEventPhase::Cancel)),
        ],
    );
    ui_audio_cue_system(&mut world);
    let ended = probe.take();
    assert_eq!(ended.len(), 3, "{ended:?}");
    assert!(
        ended
            .iter()
            .any(|c| c.0 == boxed && c.1 == UIEventId::Transition && c.2 == UIEventPhase::End)
    );
    assert!(
        ended
            .iter()
            .any(|c| c.0 == spin && c.1 == UIEventId::Animation && c.2 == UIEventPhase::End)
    );
    assert!(ended.iter().any(|c| {
        c.0 == attr
            && c.1 == UIEventId::Animation
            && c.2 == UIEventPhase::Cancel
            && c.3 == AudioCueSource::Url("sfx/a_cancel.wav".into())
    }));
}

fn state_mut(world: &mut World, entity: acacia_core::Entity) -> &mut MountedUIInstance {
    world.resource_mut::<UIDocumentStore>().get_mut(entity).unwrap()
}
