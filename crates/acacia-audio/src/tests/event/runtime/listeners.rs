use super::*;

#[cfg(feature = "dimension-3d")]
#[test]
fn event_builtins_follow_the_nearest_active_listener_and_removal() {
    let mut h = Harness::new(32);
    let id = h
        .events
        .create(Arc::new(definition(Instrument::Single {
            clip: "tone".into(),
        })))
        .unwrap();
    h.events
        .set_placement(id, Placement::At3D(glam::Vec3::X * 99.0))
        .unwrap();
    let listener = AudioListener {
        state: ListenerState {
            position: glam::Vec3::X * 100.0,
            ..Default::default()
        },
        ..Default::default()
    };
    h.audio.set_listener(7, Some(listener)).unwrap();
    h.events
        .update_spatial(0.01, |_| Some(glam::Vec3::X * 99.0));
    assert_eq!(
        h.events.instance(id).unwrap().builtins,
        [1.0, 90.0, 0.0, 0.0]
    );
    h.audio
        .set_listener(
            7,
            Some(AudioListener {
                weight: 0.0,
                ..listener
            }),
        )
        .unwrap();
    h.events
        .update_spatial(0.01, |_| Some(glam::Vec3::X * 99.0));
    assert_eq!(
        h.events.instance(id).unwrap().builtins,
        [99.0, -90.0, 0.0, 0.0]
    );
    h.audio.set_listener(0, None).unwrap();
    h.events
        .update_spatial(0.01, |_| Some(glam::Vec3::X * 99.0));
    assert_eq!(
        h.events.instance(id).unwrap().builtins,
        [f32::MAX, 0.0, 0.0, 0.0]
    );
}

#[test]
fn directional_builtins_use_the_dominant_weighted_listener_without_overflow() {
    let mut listeners = ListenerSet::default();
    listeners
        .set(
            1,
            Some(AudioListener {
                state: ListenerState {
                    position: glam::Vec3::X * 10.0,
                    ..Default::default()
                },
                weight: 3.0,
                ..Default::default()
            }),
        )
        .unwrap();
    let selection = ListenerSelection {
        mask: 3,
        blend: ListenerBlend::Weighted,
    };
    let builtins = crate::event::automation_runtime::spatial_builtins(
        &listeners,
        selection,
        glam::Vec3::X * 9.0,
        2.0,
    );
    assert_eq!(builtins, [3.0, 90.0, 0.0, 2.0]);
    listeners
        .set(
            0,
            Some(AudioListener {
                state: ListenerState {
                    position: glam::Vec3::X * -f32::MAX,
                    ..Default::default()
                },
                ..Default::default()
            }),
        )
        .unwrap();
    listeners.set(1, None).unwrap();
    let builtins = crate::event::automation_runtime::spatial_builtins(
        &listeners,
        selection,
        glam::Vec3::X * f32::MAX,
        0.0,
    );
    assert_eq!(builtins, [f32::MAX, -90.0, 0.0, 0.0]);
}
