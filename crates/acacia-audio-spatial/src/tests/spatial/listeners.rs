use super::*;
use crate::spatial::{attenuation::AttenuationModel, cone::DirectionalCone};
use acacia_benchmark_support::counting_alloc::{MemoryOperations, measure_memory_operations};

fn at(x: f32, weight: f32) -> AudioListener {
    AudioListener {
        state: ListenerState {
            position: Vec3::X * x,
            ..Default::default()
        },
        weight,
        ..Default::default()
    }
}

fn weighted() -> ListenerSelection {
    ListenerSelection {
        blend: ListenerBlend::Weighted,
        ..Default::default()
    }
}

#[test]
fn nearest_obeys_masks_enablement_and_zero_weight_without_falling_back() {
    let mut listeners = ListenerSet::default();
    listeners.set(7, Some(at(8.0, 1.0))).unwrap();
    listeners.set(2, Some(at(2.0, 1.0))).unwrap();
    let selection = ListenerSelection::default();
    let spatial: SpatialParams = SpatialParams {
        position: Vec3::X * 7.0,
        ..Default::default()
    };
    let mix = listeners.select(selection, spatial.position);
    assert_eq!(mix.dominant(&spatial).unwrap().0, 7);
    assert_eq!(mix.distance(), 1.0);
    assert_eq!(mix.iter().count(), 1);

    let mix = listeners.select(
        ListenerSelection {
            mask: 0b101,
            ..selection
        },
        spatial.position,
    );
    assert_eq!(mix.dominant(&spatial).unwrap().0, 2);
    assert_eq!(mix.distance(), 5.0);

    listeners
        .set(
            7,
            Some(AudioListener {
                enabled: false,
                ..at(8.0, 1.0)
            }),
        )
        .unwrap();
    listeners.set(2, Some(at(2.0, 0.0))).unwrap();
    assert_eq!(
        listeners
            .select(selection, spatial.position)
            .dominant(&spatial)
            .unwrap()
            .0,
        0
    );

    listeners.set(0, None).unwrap();
    let mix = listeners.select(selection, spatial.position);
    assert_eq!(mix.iter().count(), 0);
    assert!(mix.dominant(&spatial).is_none());
    assert_eq!(mix.gain(&spatial), 0.0);
    assert_eq!(mix.distance(), f32::MAX);
    listeners.set(0, Some(at(0.0, 1.0))).unwrap();
    assert_eq!(
        listeners
            .select(
                ListenerSelection {
                    mask: 0,
                    ..selection
                },
                Vec3::ZERO
            )
            .iter()
            .count(),
        0
    );
}

#[test]
fn weighted_distance_and_gain_keep_volume_separate_from_weight() {
    let mut listeners = ListenerSet::default();
    listeners.set(0, Some(at(1.0, 1.0))).unwrap();
    listeners
        .set(
            1,
            Some(AudioListener {
                volume: 2.0,
                ..at(3.0, 3.0)
            }),
        )
        .unwrap();
    let spatial: SpatialParams = SpatialParams {
        min_distance: 1.0,
        max_distance: 5.0,
        attenuation_model: AttenuationModel::Linear,
        ..Default::default()
    };
    let mix = listeners.select(weighted(), Vec3::ZERO);
    assert_eq!(
        mix.iter().map(|(_, _, weight)| weight).collect::<Vec<_>>(),
        vec![0.25, 0.75]
    );
    assert_eq!(mix.distance(), 2.5);
    assert_eq!(mix.gain(&spatial), 1.0); // 0.25 * 1 + 0.75 * 2 * 0.5
    assert_eq!(mix.dominant(&spatial).unwrap().0, 1);

    listeners
        .set(
            1,
            Some(AudioListener {
                volume: 0.0,
                ..at(3.0, 3.0)
            }),
        )
        .unwrap();
    let mix = listeners.select(weighted(), Vec3::ZERO);
    assert_eq!(mix.distance(), 2.5);
    assert_eq!(mix.gain(&spatial), 0.25);
    assert_eq!(mix.dominant(&spatial).unwrap().0, 0);
}

#[test]
fn dominant_listener_accounts_for_attenuation_and_source_cone() {
    let mut listeners = ListenerSet::default();
    listeners.set(0, Some(at(1.0, 1.0))).unwrap();
    listeners.set(1, Some(at(-4.0, 2.0))).unwrap();
    let mut spatial: SpatialParams = SpatialParams::default();
    assert_eq!(
        listeners
            .select(weighted(), Vec3::ZERO)
            .dominant(&spatial)
            .unwrap()
            .0,
        0
    );
    spatial.cone = Some(DirectionalCone {
        forward: Vec3::NEG_X,
        inner_angle: 30.0,
        outer_angle: 60.0,
        outer_gain: 0.0,
    });
    assert_eq!(
        listeners
            .select(weighted(), Vec3::ZERO)
            .dominant(&spatial)
            .unwrap()
            .0,
        1
    );
}

#[test]
fn selection_ties_are_stable_and_nearest_does_not_follow_listener_volume() {
    let mut listeners = ListenerSet::default();
    listeners.set(0, None).unwrap();
    listeners.set(6, Some(at(-1.0, 1.0))).unwrap();
    listeners.set(3, Some(at(1.0, 1.0))).unwrap();
    let spatial: SpatialParams = SpatialParams::default();
    for selection in [ListenerSelection::default(), weighted()] {
        assert_eq!(
            listeners
                .select(selection, Vec3::ZERO)
                .dominant(&spatial)
                .unwrap()
                .0,
            3
        );
    }
    listeners
        .set(
            3,
            Some(AudioListener {
                volume: 0.0,
                ..at(1.0, 1.0)
            }),
        )
        .unwrap();
    let mix = listeners.select(ListenerSelection::default(), Vec3::ZERO);
    assert_eq!(mix.dominant(&spatial).unwrap().0, 3);
    assert_eq!(mix.gain(&spatial), 0.0);
    assert_eq!(
        listeners
            .select(weighted(), Vec3::ZERO)
            .dominant(&spatial)
            .unwrap()
            .0,
        6
    );
}

#[test]
fn finite_extreme_coordinates_and_weights_do_not_overflow_selection() {
    let mut listeners = ListenerSet::default();
    listeners.set(0, Some(at(-f32::MAX, f32::MAX))).unwrap();
    listeners.set(1, Some(at(f32::MAX, f32::MAX))).unwrap();
    let spatial: SpatialParams = SpatialParams {
        position: Vec3::X * f32::MAX,
        ..Default::default()
    };
    let mix = listeners.select(weighted(), spatial.position);
    assert_eq!(mix.distance(), f32::MAX);
    assert!(mix.gain(&spatial).is_finite());
    assert_eq!(mix.dominant(&spatial).unwrap().0, 1);
    assert_eq!(
        listeners
            .select(ListenerSelection::default(), spatial.position)
            .distance(),
        0.0
    );
    assert_eq!(listeners.select(weighted(), Vec3::NAN).iter().count(), 0);
}

#[test]
fn invalid_updates_leave_the_previous_listener_intact() {
    let mut listeners = ListenerSet::default();
    let before = listeners;
    for invalid in [
        AudioListener {
            volume: -1.0,
            ..Default::default()
        },
        AudioListener {
            weight: f32::NAN,
            ..Default::default()
        },
        AudioListener {
            volume: f32::INFINITY,
            ..Default::default()
        },
        AudioListener {
            state: ListenerState {
                position: Vec3::NAN,
                ..Default::default()
            },
            ..Default::default()
        },
        AudioListener {
            state: ListenerState {
                velocity: Vec3::INFINITY,
                ..Default::default()
            },
            ..Default::default()
        },
        AudioListener {
            state: ListenerState {
                forward: Vec3::ZERO,
                ..Default::default()
            },
            ..Default::default()
        },
        AudioListener {
            state: ListenerState {
                up: Vec3::Z,
                ..Default::default()
            },
            ..Default::default()
        },
    ] {
        assert!(listeners.set(0, Some(invalid)).is_err());
        assert_eq!(listeners, before);
    }
    assert!(listeners.set(MAX_LISTENERS, None).is_err());
    assert_eq!(listeners, before);
}

#[test]
fn serialized_listener_sets_validate_orientation_and_round_trip_empty_slots() {
    let mut listeners = ListenerSet::default();
    listeners.set(7, Some(at(7.0, 2.0))).unwrap();
    let mut encoded = serde_json::to_value(listeners).unwrap();
    assert_eq!(
        serde_json::from_value::<ListenerSet>(encoded.clone()).unwrap(),
        listeners
    );
    encoded[7]["state"]["up"] = serde_json::json!([0.0, 0.0, 1.0]);
    assert!(serde_json::from_value::<ListenerSet>(encoded).is_err());
}

#[test]
fn eight_listener_selection_and_gain_evaluation_allocate_nothing() {
    let mut listeners = ListenerSet::default();
    for index in 0..MAX_LISTENERS {
        listeners
            .set(index, Some(at(index as f32, (index + 1) as f32)))
            .unwrap();
    }
    let spatial: SpatialParams = SpatialParams::default();
    let mut observed = 0.0;
    let operations = measure_memory_operations(|| {
        for selection in [ListenerSelection::default(), weighted()] {
            let mix = listeners.select(selection, Vec3::ZERO);
            observed += mix.distance() + mix.gain(&spatial);
            assert!(mix.dominant(&spatial).is_some());
        }
    });
    assert!(observed > 1.0);
    assert_eq!(operations, MemoryOperations::default());
}
