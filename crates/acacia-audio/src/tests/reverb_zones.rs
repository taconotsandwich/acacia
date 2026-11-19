use super::*;
use crate::{AudioListener, ListenerSet, ListenerState};

#[path = "reverb_zone_render.rs"]
mod render;

fn listener_at(position: Vec3) -> ListenerSet {
    let mut listeners = ListenerSet::default();
    listeners
        .set(
            0,
            Some(AudioListener {
                state: ListenerState {
                    position,
                    ..Default::default()
                },
                ..Default::default()
            }),
        )
        .unwrap();
    listeners
}

fn sphere(bus: u32, radius: f32, priority: i32) -> ReverbZone {
    ReverbZone {
        bus: BusId(bus),
        bounds: ReverbZoneBounds::Sphere {
            center: Vec3::ZERO,
            radius,
        },
        blend_distance: 2.0,
        priority,
        ..Default::default()
    }
}

fn level(mix: &runtime::ZoneMix, bus: u32, listener: usize) -> f32 {
    mix.buses
        .iter()
        .position(|value| *value == Some(BusId(bus)))
        .map_or(0.0, |slot| mix.levels[listener][slot])
}

#[test]
fn reverb_zones_blend_priority_groups_continuously_at_boundaries() {
    let prepared = PreparedReverbZones::prepare(
        [sphere(1, 100.0, 0), sphere(2, 1.0, 10), sphere(3, 1.0, 10)].into_iter(),
        &Default::default(),
    )
    .unwrap();
    let inside = prepared.mix(&listener_at(Vec3::ZERO));
    assert_eq!(level(&inside, 1, 0), 0.0);
    assert_eq!(level(&inside, 2, 0), 0.5);
    assert_eq!(level(&inside, 3, 0), 0.5);
    let edge = prepared.mix(&listener_at(Vec3::X * 2.5));
    assert_eq!(level(&edge, 1, 0), 0.5);
    assert_eq!(level(&edge, 2, 0), 0.25);
    assert_eq!(level(&edge, 3, 0), 0.25);
    let outside = prepared.mix(&listener_at(Vec3::X * 3.0));
    assert_eq!(level(&outside, 1, 0), 1.0);
    assert_eq!(level(&outside, 2, 0), 0.0);
    let near = prepared.mix(&listener_at(Vec3::X * 2.999));
    assert!((level(&near, 1, 0) - 0.999).abs() < 1e-5);
}

#[test]
fn reverb_zones_respect_rotated_boxes_listener_masks_and_disabled_zones() {
    let zone = ReverbZone {
        bus: BusId(2),
        bounds: ReverbZoneBounds::Box {
            center: Vec3::new(4.0, 0.0, 0.0),
            half_extents: Vec3::new(2.0, 1.0, 1.0),
            rotation: Quat::from_rotation_z(std::f32::consts::FRAC_PI_2),
        },
        blend_distance: 2.0,
        listener_mask: 0x80,
        ..Default::default()
    };
    let mut listeners = listener_at(Vec3::new(4.0, 1.5, 0.0));
    listeners.set(7, listeners.get(0).copied()).unwrap();
    let prepared = PreparedReverbZones::prepare([zone].into_iter(), &Default::default()).unwrap();
    let mix = prepared.mix(&listeners);
    assert_eq!(level(&mix, 2, 0), 0.0);
    assert_eq!(level(&mix, 2, 7), 1.0);
    let mut moved = *listeners.get(7).unwrap();
    moved.state.position = Vec3::new(6.0, 0.0, 0.0);
    listeners.set(7, Some(moved)).unwrap();
    assert!((level(&prepared.mix(&listeners), 2, 7) - 0.5).abs() < 1e-6);
    let disabled = PreparedReverbZones::prepare(
        [ReverbZone {
            enabled: false,
            ..zone
        }]
        .into_iter(),
        &prepared,
    )
    .unwrap();
    assert_eq!(level(&disabled.mix(&listeners), 2, 7), 0.0);
}

#[test]
fn reverb_zones_bound_storage_and_reject_invalid_values() {
    let previous = PreparedReverbZones::default();
    assert!(PreparedReverbZones::prepare((0..65).map(|_| sphere(1, 1.0, 0)), &previous).is_err());
    assert!(
        PreparedReverbZones::prepare((0..9).map(|bus| sphere(bus, 1.0, 0)), &previous).is_err()
    );
    for zone in [
        ReverbZone {
            level: f32::NAN,
            ..Default::default()
        },
        ReverbZone {
            fade_seconds: 61.0,
            ..Default::default()
        },
        ReverbZone {
            blend_distance: -1.0,
            ..Default::default()
        },
        ReverbZone {
            bounds: ReverbZoneBounds::Sphere {
                center: Vec3::ZERO,
                radius: 0.0,
            },
            ..Default::default()
        },
        ReverbZone {
            bounds: ReverbZoneBounds::Box {
                center: Vec3::ZERO,
                half_extents: Vec3::ONE,
                rotation: Quat::from_xyzw(0.0, 0.0, 0.0, 0.0),
            },
            ..Default::default()
        },
    ] {
        assert!(PreparedReverbZones::prepare([zone].into_iter(), &previous).is_err());
    }
    let full =
        PreparedReverbZones::prepare((0..8).map(|bus| sphere(bus, 1.0, 0)), &previous).unwrap();
    let replacement =
        PreparedReverbZones::prepare((1..9).map(|bus| sphere(bus, 1.0, 0)), &full).unwrap();
    for bus in 1..8 {
        assert_eq!(
            full.buses
                .iter()
                .position(|value| *value == Some(BusId(bus))),
            replacement
                .buses
                .iter()
                .position(|value| *value == Some(BusId(bus)))
        );
    }
    assert!(replacement.buses.contains(&Some(BusId(8))));
}
