use super::*;
use acacia_audio_core::engine::RawId as _;

fn layout() -> GraphLayout<Vec<BusRoute>, Vec<Option<BusSend>>> {
    let route = |id, parent| BusRoute {
        id: AudioBusId::from_raw(id),
        parent,
        vca: None,
        sidechain: None,
    };
    GraphLayout {
        routes: vec![route(0, None), route(1, Some(0))],
        sends: vec![None],
        order: [0; MAX_BUSES],
    }
}

fn send(level: f32) -> Option<BusSend> {
    Some(BusSend {
        source: 1,
        target: 0,
        level,
        tap: AudioSendTap::PostFader,
    })
}

#[test]
fn a_recording_restores_a_finite_send_and_refuses_one_that_is_not() {
    let mut layout = layout();
    layout.restore_recorded(&[send(0.5)], &[None, None]).unwrap();
    assert_eq!(layout.sends, [send(0.5)]);
    for level in [f32::NAN, f32::INFINITY] {
        assert!(layout.restore_recorded(&[send(level)], &[None, None]).is_err());
    }
    assert_eq!(layout.sends, [send(0.5)]);
}

/// The master and two children, with room for one send.
fn siblings() -> GraphLayout<Vec<BusRoute>, Vec<Option<BusSend>>> {
    let route = |id, parent| BusRoute {
        id: AudioBusId::from_raw(id),
        parent,
        vca: None,
        sidechain: None,
    };
    GraphLayout {
        routes: vec![route(0, None), route(1, Some(0)), route(2, Some(0))],
        sends: vec![None],
        order: [0; MAX_BUSES],
    }
}

fn silent_send(source: u16, target: u16) -> Option<BusSend> {
    Some(BusSend {
        source,
        target,
        level: 0.0,
        tap: AudioSendTap::PostFader,
    })
}

#[test]
fn a_restored_silent_send_orders_its_source_before_its_target() {
    let mut layout = siblings();
    layout
        .restore_recorded(&[silent_send(2, 1)], &[None, None, None])
        .unwrap();
    assert_eq!(layout.order[..3], [2, 1, 0]);
}

#[test]
fn a_restored_silent_send_that_closes_a_cycle_is_refused() {
    let mut layout = siblings();
    assert!(
        layout
            .restore_recorded(&[silent_send(0, 1)], &[None, None, None])
            .is_err()
    );
    assert_eq!(layout.sends, [None]);
}
