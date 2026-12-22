use super::*;

fn layout() -> GraphLayout<Vec<BusRoute>, Vec<Option<BusSend>>> {
    let route = |id, parent| BusRoute {
        id: AudioBusId(id),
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
