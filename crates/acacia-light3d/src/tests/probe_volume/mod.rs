use super::*;
use acacia_app::App;
use acacia_node::{NodeComponentRegistry, NodePlugin};

#[test]
fn probe_counts_round_the_spacing_and_put_a_probe_on_each_face() {
    let volume = ProbeVolume {
        size: Vector3::new(10.0, 2.4, 0.1),
        spacing: 1.0,
        ..Default::default()
    };
    // 10 cells, 2.4 rounds to 2, and a thin box still has two layers.
    assert_eq!(volume.probe_counts(), [11, 3, 2]);
    let positions = volume.probe_positions();
    assert_eq!(positions.len(), 11 * 3 * 2);
    assert_eq!(positions[0], Vec3::new(-5.0, -1.2, -0.05));
    assert_eq!(positions[1], Vec3::new(-4.0, -1.2, -0.05));
    assert_eq!(positions[11], Vec3::new(-5.0, 0.0, -0.05));
    assert_eq!(*positions.last().unwrap(), Vec3::new(5.0, 1.2, 0.05));
    let dense = ProbeVolume {
        size: Vector3::splat(100.0),
        spacing: 0.5,
        ..Default::default()
    };
    assert_eq!(dense.probe_counts(), [ProbeVolume::MAX_PROBES_PER_AXIS; 3]);
    let wide = ProbeVolume {
        size: Vector3::new(1000.0, 1.0, 1.0),
        spacing: 1.0,
        ..Default::default()
    };
    assert_eq!(wide.probe_counts(), [64, 2, 2]);
    let half = ProbeVolume {
        size: Vector3::new(2.5, 3.5, 1.0),
        spacing: 1.0,
        ..Default::default()
    };
    assert_eq!(half.probe_counts(), [4, 5, 2], "halves round away from zero");
}

#[test]
fn probe_volume_validity_rejects_empty_boxes_spacings_and_blends() {
    assert!(ProbeVolume::default().is_valid());
    for invalid in [
        ProbeVolume {
            size: Vector3::new(1.0, 0.0, 1.0),
            ..Default::default()
        },
        ProbeVolume {
            size: Vector3::splat(f32::INFINITY),
            ..Default::default()
        },
        ProbeVolume {
            spacing: 0.0,
            ..Default::default()
        },
        ProbeVolume {
            spacing: f32::NAN,
            ..Default::default()
        },
        ProbeVolume {
            blend_distance: -0.5,
            ..Default::default()
        },
    ] {
        assert!(!invalid.is_valid(), "{invalid:?}");
    }
}

#[test]
fn probe_volume_round_trips_through_the_scene_descriptor() {
    let mut app = App::new();
    app.add_plugin(NodePlugin);
    app.add_plugin(crate::LightPlugin3D);
    let source = app.world.spawn();
    let target = app.world.spawn();
    let volume = ProbeVolume {
        mode: ProbeVolumeMode::Baked,
        size: Vector3::new(8.0, 4.0, 6.0),
        spacing: 0.5,
        blend_distance: 0.25,
        priority: -3,
    };
    app.world.add_component(source, volume.clone());
    let registry = app.world.remove_resource::<NodeComponentRegistry>().unwrap();
    let descriptor = registry.get_by_name("ProbeVolume").unwrap();
    let key = acacia_api_desc::DescriptorKey::new("acacia.render3d.ProbeVolume").unwrap();
    assert!(registry.get_by_descriptor_key(&key).is_some());
    let data = descriptor.serialize_fn.as_ref().unwrap()(&app.world, source)
        .unwrap()
        .unwrap();
    (descriptor.deserialize_fn)(&mut app.world, target, &data).unwrap();
    assert_eq!(app.world.get_component::<ProbeVolume>(target).as_deref(), Some(&volume));
}

#[test]
fn lighting_bake_profile_defaults_and_validity() {
    let profile = crate::LightingBakeProfile::default();
    assert_eq!((profile.samples, profile.bounces, profile.seed), (256, 3, 0));
    assert!(profile.is_valid());
    assert!(!crate::LightingBakeProfile { samples: 0, ..profile }.is_valid());
}
