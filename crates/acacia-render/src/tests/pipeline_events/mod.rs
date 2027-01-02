use acacia_core::engine::EntityBits;
use std::sync::{Arc, Mutex};

use acacia_core::Entity;
use acacia_ecs::World;

use super::*;

#[test]
fn subscribe_dispatches_in_order_and_unsubscribe_removes_handler() {
    let events = RenderPipelineEvents::default();
    let log = Arc::new(Mutex::new(Vec::<(RenderPipelineEventKind, &'static str)>::new()));

    let log_a = Arc::clone(&log);
    let id_a = events.subscribe(RenderPipelineEventKind::BeginFrameRendering, move |evt| {
        assert!(evt.camera().is_none());
        log_a.lock().unwrap().push((evt.kind(), "a"));
    });
    let log_b = Arc::clone(&log);
    let id_b = events.subscribe(RenderPipelineEventKind::BeginFrameRendering, move |evt| {
        log_b.lock().unwrap().push((evt.kind(), "b"));
    });
    let log_cam = Arc::clone(&log);
    let id_cam = events.subscribe(RenderPipelineEventKind::BeginCameraRendering, move |evt| {
        assert!(evt.camera().is_some());
        log_cam.lock().unwrap().push((evt.kind(), "cam"));
    });
    assert_ne!(id_a, 0);
    assert_ne!(id_a, id_b);
    assert_ne!(id_b, id_cam);

    events.emit(&RenderPipelineEvent::frame(
        RenderPipelineEventKind::BeginFrameRendering,
    ));
    assert_eq!(
        *log.lock().unwrap(),
        vec![
            (RenderPipelineEventKind::BeginFrameRendering, "a"),
            (RenderPipelineEventKind::BeginFrameRendering, "b"),
        ]
    );

    assert!(events.unsubscribe(id_a));
    assert!(!events.unsubscribe(id_a));

    log.lock().unwrap().clear();
    events.emit(&RenderPipelineEvent::frame(
        RenderPipelineEventKind::BeginFrameRendering,
    ));
    let cam = AcaciaRenderCamera::new(320, 240).with_entity(Some(Entity::new(5, 1)));
    events.emit(&RenderPipelineEvent::camera_event(
        RenderPipelineEventKind::BeginCameraRendering,
        cam,
    ));
    assert_eq!(
        *log.lock().unwrap(),
        vec![
            (RenderPipelineEventKind::BeginFrameRendering, "b"),
            (RenderPipelineEventKind::BeginCameraRendering, "cam"),
        ]
    );
}

#[test]
fn panicking_handler_is_isolated_and_host_callback_receives_events() {
    type RecordedEvents = Arc<Mutex<Vec<(RenderPipelineEventKind, Option<u32>)>>>;
    struct RecordingHost(RecordedEvents);
    impl RenderPipelineEventCallback for RecordingHost {
        fn on_event(&self, event: &RenderPipelineEvent) {
            self.0
                .lock()
                .unwrap()
                .push((event.kind(), event.camera().and_then(|c| c.entity()).map(Entity::index)));
        }
    }

    let mut world = World::new();
    let host_log = Arc::new(Mutex::new(Vec::new()));
    install_render_pipeline_event_host(&mut world, Arc::new(RecordingHost(Arc::clone(&host_log))));

    let after_panic = Arc::new(Mutex::new(false));
    let events = world.resource::<RenderPipelineEvents>().clone();
    let _ = events.subscribe(RenderPipelineEventKind::EndCameraRendering, |_| {
        panic!("intentional handler panic");
    });
    let flag = Arc::clone(&after_panic);
    let _ = events.subscribe(RenderPipelineEventKind::EndCameraRendering, move |_| {
        *flag.lock().unwrap() = true;
    });

    let camera = AcaciaRenderCamera::new(64, 64).with_entity(Some(Entity::new(42, 1)));
    emit_render_pipeline_event(
        &world,
        &RenderPipelineEvent::camera_event(RenderPipelineEventKind::EndCameraRendering, camera),
    );
    assert!(*after_panic.lock().unwrap());
    assert_eq!(
        *host_log.lock().unwrap(),
        vec![(RenderPipelineEventKind::EndCameraRendering, Some(42))]
    );

    clear_render_pipeline_event_host(&mut world);
    host_log.lock().unwrap().clear();
    emit_render_pipeline_event(
        &world,
        &RenderPipelineEvent::frame(RenderPipelineEventKind::EndFrameRendering),
    );
    assert!(host_log.lock().unwrap().is_empty());
}

#[test]
fn event_kind_discriminants_round_trip() {
    for kind in [
        RenderPipelineEventKind::BeginFrameRendering,
        RenderPipelineEventKind::EndFrameRendering,
        RenderPipelineEventKind::BeginCameraRendering,
        RenderPipelineEventKind::EndCameraRendering,
    ] {
        assert_eq!(render_pipeline_event_kind_from_u8(kind as u8), Some(kind));
    }
    assert_eq!(render_pipeline_event_kind_from_u8(4), None);
}
