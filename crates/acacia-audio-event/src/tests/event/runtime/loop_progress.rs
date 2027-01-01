use super::*;
use acacia_audio_clock::Quantization;
use acacia_audio_core::AudioEventId;
use acacia_audio_device::notices::{AudioMarkerNotice, PendingNotice};
use acacia_audio_event_model::AudioEventDefinition;
use acacia_audio_event_model::EventCommand;
use acacia_audio_event_model::EventLayer;
use acacia_audio_event_model::Instrument;
use acacia_audio_event_model::Marker;
use acacia_audio_event_model::Region;
use acacia_audio_event_model::TimelineAction;

fn looping() -> AudioEventDefinition {
    let mut data = definition(Instrument::Layered {
        layers: vec![
            EventLayer {
                clip: "tone".into(),
                volume: 0.25,
                playback_rate: 1.0,
                ..Default::default()
            },
            EventLayer {
                clip: "tone".into(),
                volume: 0.25,
                playback_rate: 2.0,
                ..Default::default()
            },
        ],
    });
    data.timeline.loop_region = Some(Region {
        name: "loop".into(),
        start: 0.002,
        end: 0.004,
    });
    data.timeline.markers = [0.0, 0.002, 0.003, 0.004, 0.006]
        .into_iter()
        .enumerate()
        .map(|(index, position_seconds)| Marker {
            name: index.to_string(),
            position_seconds,
        })
        .collect();
    data
}

fn begin(h: &mut Harness, data: AudioEventDefinition) -> AudioEventId {
    h.clip("tone", 4800);
    let id = h.events.create(Arc::new(data)).unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    id
}

fn markers(h: &mut Harness) -> Vec<(u32, u64)> {
    h.events
        .drain_notices()
        .filter_map(|notice| match notice {
            PendingNotice::Marker(AudioMarkerNotice {
                index: marker,
                dsp_sample,
                ..
            }) => Some((marker, dsp_sample)),
            _ => None,
        })
        .collect()
}

#[test]
fn layered_loops_wrap_the_shared_clock_and_repeat_markers_until_key_off() {
    let mut h = Harness::new(32);
    let id = begin(&mut h, looping());
    h.render(400);
    h.tick();
    assert!((h.events.timeline_position(id) - 112.0 / 48_000.0).abs() < 1e-9);
    assert!((h.events.instance(id).unwrap().played_seconds - 400.0 / 48_000.0).abs() < 1e-9);
    assert_eq!(
        markers(&mut h),
        [
            (0, 0),
            (1, 96),
            (2, 144),
            (1, 192),
            (2, 240),
            (1, 288),
            (2, 336),
            (1, 384)
        ]
    );
    h.events.key_off(id).unwrap();
    h.tick();
    h.render(240);
    h.tick();
    assert!((h.events.timeline_position(id) - 352.0 / 48_000.0).abs() < 1e-9);
    assert_eq!(markers(&mut h), [(2, 432), (3, 480), (4, 576)]);
}

#[test]
fn layered_markers_wait_for_a_rendered_boundary_and_pause_without_duplicates() {
    let mut h = Harness::new(32);
    let id = begin(&mut h, looping());
    h.render(96);
    h.tick();
    assert_eq!(markers(&mut h), [(0, 0)]);
    h.tick();
    assert!(markers(&mut h).is_empty());
    h.render(96);
    h.tick();
    assert_eq!(markers(&mut h), [(1, 96), (2, 144)]);
    h.events.pause(id).unwrap();
    h.tick();
    h.render(200);
    h.tick();
    assert!(markers(&mut h).is_empty());
    assert!((h.events.timeline_position(id) - 96.0 / 48_000.0).abs() < 1e-9);
    h.events.resume(id).unwrap();
    h.tick();
    h.render(1);
    h.tick();
    assert_eq!(markers(&mut h), [(1, 392)]);
    h.tick();
    assert!(markers(&mut h).is_empty());
}

fn child(h: &mut Harness) {
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    let mut data = definition(Instrument::Programmer { name: "child".into() });
    data.name = "child".into();
    data.max_instances = 16;
    acacia_loader::engine::handle_set_loaded(&handle, acacia_audio_event_model::AudioEvent::from(data));
    h.definitions.insert("child".into(), handle);
}

#[test]
fn delayed_layered_updates_deliver_every_loop_action_in_sample_order() {
    let mut h = Harness::new(32);
    child(&mut h);
    let mut data = looping();
    data.timeline.actions = vec![TimelineAction {
        position_seconds: 0.002,
        command: EventCommand::StartEvent {
            event: "child".into(),
            parameters: Default::default(),
        },
    }];
    begin(&mut h, data);
    h.render(400);
    h.tick();
    let times: Vec<_> = h
        .events
        .instances
        .values()
        .filter(|instance| instance.asset_reference() == "child")
        .map(|instance| instance.start_at.as_ref().unwrap().deadline_sample())
        .collect();
    assert_eq!(times, [96, 192, 288, 384]);
    h.tick();
    assert_eq!(h.events.instances.len(), 5);
}

#[test]
fn layered_catch_up_is_bounded_and_reports_lost_markers_or_actions() {
    for actions in [false, true] {
        let mut h = Harness::new(32);
        child(&mut h);
        let mut data = looping();
        data.timeline.loop_region = Some(Region {
            name: "tiny".into(),
            start: 0.0,
            end: 1.0 / 48_000.0,
        });
        data.timeline.markers = vec![Marker {
            name: "start".into(),
            position_seconds: 0.0,
        }];
        if actions {
            data.timeline.actions = vec![TimelineAction {
                position_seconds: 0.0,
                command: EventCommand::StartEvent {
                    event: "child".into(),
                    parameters: Default::default(),
                },
            }];
        }
        let id = begin(&mut h, data);
        h.render(10_000);
        h.tick();
        assert!(h.events.notices.dropped() > 0);
        assert!(markers(&mut h).len() <= 4096);
        if actions {
            assert!(h.events.instance(id).unwrap().error().unwrap().contains("overflow"));
            assert_eq!(h.events.instances.len(), 1);
        } else {
            assert!(h.events.instance(id).unwrap().error().is_none());
            assert_eq!(h.events.timeline_position(id), 0.0);
        }
    }
}
