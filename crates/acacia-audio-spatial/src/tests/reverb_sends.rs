use acacia_audio_core::AudioBusId;
use acacia_audio_core::engine::RawId as _;
use acacia_core::SettingOverride;
#[cfg(feature = "dimension-3d")]
use acacia_core::Vector3;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_core::engine::ToScript;
use acacia_zone::ZoneOverride;

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use glam::Vec3;

#[cfg(feature = "dimension-2d")]
use acacia_benchmark_support::allocations_during;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_core::{AssetId, Entity};
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_ecs::World;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_loader::Handle;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_zone::ZoneProfile;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_zone::engine::{ZoneProfileHandle, insert_zone_override, install_zones, prepare_zones};
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use std::collections::HashMap;
#[cfg(feature = "dimension-2d")]
use std::hint::black_box;

#[cfg(feature = "dimension-2d")]
use acacia_ecs::WorldTransform2D;
#[cfg(feature = "dimension-2d")]
use acacia_zone::{PlacedZone2D, Zone2D, ZoneShape2D};
#[cfg(feature = "dimension-2d")]
use glam::Vec2;

#[cfg(feature = "dimension-3d")]
use acacia_ecs::WorldTransform3D;
#[cfg(all(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_zone::PlacedZone3D;
#[cfg(feature = "dimension-3d")]
use acacia_zone::{Zone3D, ZoneShape3D};
#[cfg(feature = "dimension-3d")]
use glam::Quat;

#[cfg(feature = "dimension-2d")]
use crate::MAX_PARRY_STACK_DEPTH;
#[cfg(feature = "dimension-2d")]
use crate::MAX_REVERB_BUSES;
use crate::reverb_snapshot::RecordedAudioSendPayload;
#[cfg(feature = "dimension-2d")]
use crate::reverb_snapshot::{RecordedAudioRoomSend2D, RecordedAudioSoftSend2D};
#[cfg(all(feature = "dimension-2d", feature = "dimension-3d"))]
use crate::reverb_snapshot::{RecordedAudioRoomSend3D, RecordedAudioSoftSend3D};
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use crate::{
    AudioGeometryDimension, AudioListener, AudioRoom, AudioZoneBindings, ListenerSet, ListenerZoneFilter,
    ZoneLayerMask, ZoneMix, compile_audio_reverb_zones,
};
use crate::{AudioReverbSend, PreparedAudioReverbZones, RecordedAudioReverbZones};

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
fn level(mix: &ZoneMix, bus: u32, listener: usize) -> f64 {
    mix.buses
        .iter()
        .position(|value| *value == Some(AudioBusId::from_raw(bus)))
        .map_or(0.0, |slot| mix.levels[listener][slot])
}

#[cfg(feature = "dimension-3d")]
fn fade(mix: &ZoneMix, bus: u32) -> Option<f32> {
    mix.buses
        .iter()
        .position(|value| *value == Some(AudioBusId::from_raw(bus)))
        .and_then(|slot| mix.fades[slot])
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
fn listener_at(position: Vec3, dimension: AudioGeometryDimension, layers: u32) -> ListenerSet {
    let mut listeners = ListenerSet::default();
    listeners
        .set(
            0,
            Some(AudioListener {
                position: position.to_script(),
                ..Default::default()
            }),
        )
        .unwrap();
    listeners
        .set_zone_filter(
            0,
            ListenerZoneFilter {
                dimension,
                layers: acacia_zone::ZoneLayerMask::new(layers),
            },
        )
        .unwrap();
    listeners
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
fn register_zone_overrides(world: &mut World) {
    install_zones(world);
    let reverb_send = {
        let registry = world.resource::<acacia_zone::ZoneOverrideRegistry>();
        let batch = acacia_zone::engine::begin_zone_registration(&registry, "acacia-audio-spatial").unwrap();
        let reverb_send = batch.register::<AudioReverbSend>().unwrap();
        batch.commit().unwrap();
        reverb_send
    };
    world.insert_resource(AudioZoneBindings { reverb_send });
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
fn profile_handle(bindings: &AudioZoneBindings, send: AudioReverbSend) -> Handle<ZoneProfile> {
    let mut profile = ZoneProfile::default();
    insert_zone_override(&mut profile, &bindings.reverb_send, send).unwrap();
    let handle = Handle::new(AssetId::new());
    assert!(acacia_loader::engine::handle_set_loading(&handle));
    assert!(acacia_loader::engine::handle_set_loaded(&handle, profile));
    handle
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
fn send(bus: &str, level: f32, listener_mask: u32, fade_seconds: f32) -> AudioReverbSend {
    AudioReverbSend {
        bus: SettingOverride::set(bus.to_string()),
        level: SettingOverride::set(level),
        listener_mask: SettingOverride::set(listener_mask),
        fade_seconds: SettingOverride::set(fade_seconds),
    }
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
fn compile_world(
    world: &mut World,
    previous: &PreparedAudioReverbZones,
    room_entities: &HashMap<Entity, &AudioRoom>,
    resolve_bus: impl FnMut(&str) -> Option<AudioBusId>,
) -> Result<PreparedAudioReverbZones, acacia_audio_core::AudioError> {
    prepare_zones(world);
    let bindings = world.resource::<AudioZoneBindings>().clone();
    #[cfg(feature = "dimension-2d")]
    let snap_2d = acacia_zone::engine::snapshot_2d(world);
    #[cfg(feature = "dimension-3d")]
    let snap_3d = acacia_zone::engine::snapshot_3d(world);
    compile_audio_reverb_zones(
        previous,
        &bindings,
        #[cfg(feature = "dimension-2d")]
        Some(&snap_2d),
        #[cfg(feature = "dimension-3d")]
        Some(&snap_3d),
        room_entities,
        resolve_bus,
    )
}

#[test]
fn reverb_send_schema_validates_bounds_and_playback_requirements() {
    let schema = AudioReverbSend::schema();
    assert_eq!(schema.type_name, "acacia.audio.ReverbSend");
    assert!(AudioReverbSend::default().validate_for_playback().is_err());

    for invalid in [
        AudioReverbSend {
            bus: SettingOverride::set("reverb".to_string()),
            listener_mask: SettingOverride::set(0x100),
            ..Default::default()
        },
        AudioReverbSend {
            bus: SettingOverride::set("reverb".to_string()),
            level: SettingOverride::set(-0.1),
            ..Default::default()
        },
        AudioReverbSend {
            bus: SettingOverride::set("reverb".to_string()),
            level: SettingOverride::set(f32::NAN),
            ..Default::default()
        },
        AudioReverbSend {
            bus: SettingOverride::set("reverb".to_string()),
            fade_seconds: SettingOverride::set(-0.01),
            ..Default::default()
        },
        AudioReverbSend {
            bus: SettingOverride::set("reverb".to_string()),
            fade_seconds: SettingOverride::set(61.0),
            ..Default::default()
        },
    ] {
        assert!(invalid.validate_for_playback().is_err(), "{invalid:?}");
    }

    let valid_high_level = AudioReverbSend {
        bus: SettingOverride::set("reverb".to_string()),
        level: SettingOverride::set(2.75),
        listener_mask: SettingOverride::set(0xFF),
        fade_seconds: SettingOverride::set(60.0),
    };
    assert!(valid_high_level.validate_for_playback().is_ok());

    let mut payload = RecordedAudioSendPayload {
        bus: AudioBusId::from_raw(1),
        layers: u32::MAX,
        listener_mask: 0xFF,
        weight: 1.0,
        blend_distance: 0.0,
        level: 2.0,
        fade_seconds: 0.05,
    };
    assert!(payload.validate().is_ok());
    payload.blend_distance = -1.0;
    assert!(payload.validate().is_err());
    payload.blend_distance = 0.0;
    payload.weight = 1.5;
    assert!(payload.validate().is_err());
    let prepared = PreparedAudioReverbZones::from_recorded(RecordedAudioReverbZones::default()).unwrap();
    assert!(prepared.buses().iter().all(Option::is_none));
}

#[cfg(feature = "dimension-3d")]
#[test]
fn normalized_send_scales_above_one_and_preserves_priority_occlusion() {
    let mut world = World::new();
    register_zone_overrides(&mut world);
    let bindings = world.resource::<AudioZoneBindings>().clone();

    let mut add_sphere = |radius: f32, priority: i32, send_value: AudioReverbSend| {
        let e = world.spawn();
        world.add_component(e, WorldTransform3D::default());
        world.add_component(
            e,
            Zone3D::default()
                .with_shape(ZoneShape3D::sphere(radius))
                .unwrap()
                .with_priority(priority)
                .with_blend_distance(2.0)
                .unwrap()
                .with_weight(1.0)
                .unwrap()
                .with_layers(ZoneLayerMask::ALL)
                .with_profile_handle(profile_handle(&bindings, send_value)),
        );
    };

    add_sphere(100.0, 0, send("b1", 2.5, 0xFF, 0.25));
    add_sphere(1.0, 10, send("b2", 1.0, 0xFF, 0.1));
    add_sphere(1.0, 10, send("b3", 0.5, 0xFF, 0.5));

    let bus_map = |name: &str| match name {
        "b1" => Some(AudioBusId::from_raw(1)),
        "b2" => Some(AudioBusId::from_raw(2)),
        "b3" => Some(AudioBusId::from_raw(3)),
        _ => None,
    };
    let mut prepared = compile_world(
        &mut world,
        &PreparedAudioReverbZones::default(),
        &HashMap::new(),
        bus_map,
    )
    .unwrap();

    let inside = prepared.mix(&listener_at(Vec3::ZERO, AudioGeometryDimension::ThreeD, u32::MAX));
    assert_eq!(level(&inside, 1, 0), 0.0);
    assert!((level(&inside, 2, 0) - 0.5).abs() < 1e-6);
    assert!((level(&inside, 3, 0) - 0.25).abs() < 1e-6);
    assert_eq!(fade(&inside, 2), Some(0.1));
    assert_eq!(fade(&inside, 3), Some(0.5));

    let edge = prepared.mix(&listener_at(Vec3::X * 2.0, AudioGeometryDimension::ThreeD, u32::MAX));
    assert!((level(&edge, 2, 0) - 0.5).abs() < 1e-6);
    assert!((level(&edge, 3, 0) - 0.25).abs() < 1e-6);
    assert_eq!(level(&edge, 1, 0), 0.0);

    let partial = prepared.mix(&listener_at(Vec3::X * 2.5, AudioGeometryDimension::ThreeD, u32::MAX));
    assert!((level(&partial, 2, 0) - 0.25).abs() < 1e-6);
    assert!((level(&partial, 3, 0) - 0.125).abs() < 1e-6);
    assert!((level(&partial, 1, 0) - 1.25).abs() < 1e-6);

    let outside = prepared.mix(&listener_at(Vec3::X * 3.0, AudioGeometryDimension::ThreeD, u32::MAX));
    assert!((level(&outside, 1, 0) - 2.5).abs() < 1e-6);
    assert_eq!(level(&outside, 2, 0), 0.0);

    let near = prepared.mix(&listener_at(Vec3::X * 2.999, AudioGeometryDimension::ThreeD, u32::MAX));
    assert!((level(&near, 1, 0) - 2.4975).abs() < 1e-3);
}

#[cfg(feature = "dimension-3d")]
#[test]
fn zone_weight_scales_its_send_inside_and_across_the_blend() {
    let mut world = World::new();
    register_zone_overrides(&mut world);
    let bindings = world.resource::<AudioZoneBindings>().clone();
    let zone = world.spawn();
    world.add_component(zone, WorldTransform3D::default());
    world.add_component(
        zone,
        Zone3D::default()
            .with_shape(ZoneShape3D::sphere(1.0))
            .unwrap()
            .with_blend_distance(2.0)
            .unwrap()
            .with_weight(0.5)
            .unwrap()
            .with_profile_handle(profile_handle(&bindings, send("half", 1.0, 0xFF, 0.1))),
    );
    let mut prepared = compile_world(
        &mut world,
        &PreparedAudioReverbZones::default(),
        &HashMap::new(),
        |name| (name == "half").then_some(AudioBusId::from_raw(1)),
    )
    .unwrap();

    let inside = prepared.mix(&listener_at(Vec3::ZERO, AudioGeometryDimension::ThreeD, u32::MAX));
    assert!((level(&inside, 1, 0) - 0.5).abs() < 1e-6);
    // Halfway across the blend the falloff of 0.5 meets the weight of 0.5.
    let blended = prepared.mix(&listener_at(Vec3::X * 2.0, AudioGeometryDimension::ThreeD, u32::MAX));
    assert!((level(&blended, 1, 0) - 0.25).abs() < 1e-6);
}

#[cfg(feature = "dimension-3d")]
#[test]
fn eligibility_filters_out_high_priority_zones_before_group_coverage() {
    let mut world = World::new();
    register_zone_overrides(&mut world);
    let bindings = world.resource::<AudioZoneBindings>().clone();

    let e_masked = world.spawn();
    world.add_component(e_masked, WorldTransform3D::default());
    world.add_component(
        e_masked,
        Zone3D::default()
            .with_shape(ZoneShape3D::Global)
            .unwrap()
            .with_priority(100)
            .with_weight(1.0)
            .unwrap()
            .with_layers(acacia_zone::ZoneLayerMask::new(0b01))
            .with_profile_handle(profile_handle(&bindings, send("high", 1.0, 0x02, 0.2))),
    );

    let e_zero_weight = world.spawn();
    world.add_component(e_zero_weight, WorldTransform3D::default());
    world.add_component(
        e_zero_weight,
        Zone3D::default()
            .with_shape(ZoneShape3D::Global)
            .unwrap()
            .with_priority(100)
            .with_weight(0.0)
            .unwrap()
            .with_layers(acacia_zone::ZoneLayerMask::new(0b10))
            .with_profile_handle(profile_handle(&bindings, send("high", 1.0, 0x01, 0.2))),
    );

    let e_low = world.spawn();
    world.add_component(e_low, WorldTransform3D::default());
    world.add_component(
        e_low,
        Zone3D::default()
            .with_shape(ZoneShape3D::Global)
            .unwrap()
            .with_priority(0)
            .with_weight(1.0)
            .unwrap()
            .with_layers(acacia_zone::ZoneLayerMask::new(0b01))
            .with_profile_handle(profile_handle(&bindings, send("low", 0.8, 0x01, 0.1))),
    );

    let resolver = |name: &str| match name {
        "high" => Some(AudioBusId::from_raw(10)),
        "low" => Some(AudioBusId::from_raw(20)),
        _ => None,
    };
    let mut prepared = compile_world(
        &mut world,
        &PreparedAudioReverbZones::default(),
        &HashMap::new(),
        resolver,
    )
    .unwrap();
    let mix = prepared.mix(&listener_at(Vec3::ZERO, AudioGeometryDimension::ThreeD, 0b01));
    assert_eq!(level(&mix, 10, 0), 0.0);
    assert!((level(&mix, 20, 0) - 0.8).abs() < 1e-6);
}

#[cfg(feature = "dimension-3d")]
#[test]
fn rotated_boxes_listener_masks_and_disabled_zones_work() {
    let mut world = World::new();
    register_zone_overrides(&mut world);
    let bindings = world.resource::<AudioZoneBindings>().clone();

    let entity = world.spawn();
    world.add_component(
        entity,
        acacia_ecs::Transform3D::identity()
            .with_local_position(Vector3::new(4.0, 0.0, 0.0))
            .with_local_rotation(Quat::from_rotation_z(std::f32::consts::FRAC_PI_2).to_script())
            .with_local_scale(Vector3::ONE)
            .to_world(),
    );
    world.add_component(
        entity,
        Zone3D::default()
            .with_shape(ZoneShape3D::cuboid(Vector3::new(4.0, 2.0, 2.0)))
            .unwrap()
            .with_blend_distance(2.0)
            .unwrap()
            .with_weight(1.0)
            .unwrap()
            .with_layers(acacia_zone::ZoneLayerMask::new(0x04))
            .with_profile_handle(profile_handle(&bindings, send("box_bus", 1.0, 0x80, 0.05))),
    );

    let mut listeners = listener_at(Vec3::new(4.0, 1.5, 0.0), AudioGeometryDimension::ThreeD, 0x04);
    listeners.set(7, listeners.get(0).copied()).unwrap();
    listeners
        .set_zone_filter(
            7,
            ListenerZoneFilter {
                dimension: AudioGeometryDimension::ThreeD,
                layers: acacia_zone::ZoneLayerMask::new(0x04),
            },
        )
        .unwrap();

    let mut prepared = compile_world(
        &mut world,
        &PreparedAudioReverbZones::default(),
        &HashMap::new(),
        |name| (name == "box_bus").then_some(AudioBusId::from_raw(2)),
    )
    .unwrap();
    let mix = prepared.mix(&listeners);
    assert_eq!(level(&mix, 2, 0), 0.0);
    assert_eq!(level(&mix, 2, 7), 1.0);

    let mut moved = *listeners.get(7).unwrap();
    moved.position = Vector3::new(6.0, 0.0, 0.0);
    listeners.set(7, Some(moved)).unwrap();
    assert!((level(&prepared.mix(&listeners), 2, 7) - 0.5).abs() < 1e-6);

    world.set_component_enabled::<Zone3D>(entity, false);
    let mut disabled = compile_world(&mut world, &prepared, &HashMap::new(), |_| {
        Some(AudioBusId::from_raw(2))
    })
    .unwrap();
    assert_eq!(level(&disabled.mix(&listeners), 2, 7), 0.0);
}

#[cfg(feature = "dimension-3d")]
#[test]
fn more_than_64_regions_compile_and_rejects_9th_bus_empty_bus_or_unknown_bus() {
    let mut world = World::new();
    register_zone_overrides(&mut world);
    let bindings = world.resource::<AudioZoneBindings>().clone();

    for i in 0..80 {
        let e = world.spawn();
        world.add_component(
            e,
            acacia_ecs::Transform3D::identity()
                .with_local_position(Vector3::new(i as f32 * 10.0, 0.0, 0.0))
                .to_world(),
        );
        world.add_component(
            e,
            Zone3D::default()
                .with_shape(ZoneShape3D::sphere(1.0))
                .unwrap()
                .with_priority(i)
                .with_profile_handle(profile_handle(&bindings, send("shared", 1.0, 0xFF, 0.05))),
        );
    }

    let prepared = compile_world(
        &mut world,
        &PreparedAudioReverbZones::default(),
        &HashMap::new(),
        |name| (name == "shared").then_some(AudioBusId::from_raw(1)),
    )
    .unwrap();
    assert_eq!(
        prepared.buses(),
        &[Some(AudioBusId::from_raw(1)), None, None, None, None, None, None, None]
    );

    let mut world8 = World::new();
    register_zone_overrides(&mut world8);
    let bindings8 = world8.resource::<AudioZoneBindings>().clone();
    let mut entities = Vec::new();
    for bus in 0..8u32 {
        let e = world8.spawn();
        world8.add_component(e, WorldTransform3D::default());
        world8.add_component(
            e,
            Zone3D::default()
                .with_shape(ZoneShape3D::Global)
                .unwrap()
                .with_profile_handle(profile_handle(&bindings8, send(&format!("b{bus}"), 1.0, 0xFF, 0.05))),
        );
        entities.push(e);
    }
    let parse_bus = |name: &str| {
        name.strip_prefix('b')
            .and_then(|s| s.parse::<u32>().ok())
            .map(AudioBusId::from_raw)
    };
    let full = compile_world(
        &mut world8,
        &PreparedAudioReverbZones::default(),
        &HashMap::new(),
        parse_bus,
    )
    .unwrap();

    world8.despawn(entities[0]);
    let e8 = world8.spawn();
    world8.add_component(e8, WorldTransform3D::default());
    world8.add_component(
        e8,
        Zone3D::default()
            .with_shape(ZoneShape3D::Global)
            .unwrap()
            .with_profile_handle(profile_handle(&bindings8, send("b8", 1.0, 0xFF, 0.05))),
    );
    let replacement = compile_world(&mut world8, &full, &HashMap::new(), parse_bus).unwrap();
    for bus in 1..8 {
        assert_eq!(
            full.buses().iter().position(|v| *v == Some(AudioBusId::from_raw(bus))),
            replacement
                .buses()
                .iter()
                .position(|v| *v == Some(AudioBusId::from_raw(bus))),
        );
    }
    assert!(replacement.buses().contains(&Some(AudioBusId::from_raw(8))));

    let e9 = world8.spawn();
    world8.add_component(e9, WorldTransform3D::default());
    world8.add_component(
        e9,
        Zone3D::default()
            .with_shape(ZoneShape3D::Global)
            .unwrap()
            .with_profile_handle(profile_handle(&bindings8, send("b9", 1.0, 0xFF, 0.05))),
    );
    assert!(compile_world(&mut world8, &replacement, &HashMap::new(), parse_bus).is_err());

    world8.despawn(e9);
    assert!(compile_world(&mut world8, &replacement, &HashMap::new(), |_| None).is_err());

    let mut empty_world = World::new();
    register_zone_overrides(&mut empty_world);
    let empty_bindings = empty_world.resource::<AudioZoneBindings>().clone();
    let e_empty = empty_world.spawn();
    empty_world.add_component(e_empty, WorldTransform3D::default());
    empty_world.add_component(
        e_empty,
        Zone3D::default()
            .with_shape(ZoneShape3D::Global)
            .unwrap()
            .with_profile_handle(profile_handle(&empty_bindings, send("", 1.0, 0xFF, 0.05))),
    );
    assert!(
        compile_world(
            &mut empty_world,
            &PreparedAudioReverbZones::default(),
            &HashMap::new(),
            |_| Some(AudioBusId::from_raw(1))
        )
        .is_err()
    );
}

#[cfg(feature = "dimension-3d")]
#[test]
fn room_entity_evaluates_once_via_hard_membership_alongside_soft_zones() {
    let mut world = World::new();
    register_zone_overrides(&mut world);
    let bindings = world.resource::<AudioZoneBindings>().clone();

    let hall = AudioRoom::default().with_name("Hall").unwrap();
    let closet = AudioRoom::default().with_name("Closet").unwrap();

    let e_hall = world.spawn();
    world.add_component(e_hall, WorldTransform3D::default());
    world.add_component(
        e_hall,
        Zone3D::default()
            .with_shape(ZoneShape3D::sphere(10.0))
            .unwrap()
            .with_priority(1)
            .with_blend_distance(5.0)
            .unwrap()
            .with_weight(0.6)
            .unwrap()
            .with_layers(ZoneLayerMask::ALL)
            .with_profile_handle(profile_handle(&bindings, send("hall", 1.0, 0xFF, 0.05))),
    );

    let e_closet = world.spawn();
    world.add_component(e_closet, WorldTransform3D::default());
    world.add_component(
        e_closet,
        Zone3D::default()
            .with_shape(ZoneShape3D::sphere(2.0))
            .unwrap()
            .with_priority(10)
            .with_blend_distance(0.0)
            .unwrap()
            .with_weight(1.0)
            .unwrap()
            .with_layers(ZoneLayerMask::ALL),
    );

    let e_soft = world.spawn();
    world.add_component(e_soft, WorldTransform3D::default());
    world.add_component(
        e_soft,
        Zone3D::default()
            .with_shape(ZoneShape3D::Global)
            .unwrap()
            .with_priority(0)
            .with_weight(1.0)
            .unwrap()
            .with_layers(ZoneLayerMask::ALL)
            .with_profile_handle(profile_handle(&bindings, send("outdoors", 1.0, 0xFF, 0.05))),
    );

    let mut room_entities = HashMap::new();
    room_entities.insert(e_hall, &hall);
    room_entities.insert(e_closet, &closet);

    let resolver = |name: &str| match name {
        "hall" => Some(AudioBusId::from_raw(1)),
        "outdoors" => Some(AudioBusId::from_raw(2)),
        _ => None,
    };
    let mut prepared = compile_world(
        &mut world,
        &PreparedAudioReverbZones::default(),
        &room_entities,
        resolver,
    )
    .unwrap();

    let mix_closet = prepared.mix(&listener_at(Vec3::ZERO, AudioGeometryDimension::ThreeD, u32::MAX));
    assert_eq!(level(&mix_closet, 1, 0), 0.0);
    assert!((level(&mix_closet, 2, 0) - 1.0).abs() < 1e-6);

    let mix_hall = prepared.mix(&listener_at(Vec3::X * 5.0, AudioGeometryDimension::ThreeD, u32::MAX));
    assert!((level(&mix_hall, 1, 0) - 0.6).abs() < 1e-6);
    assert!((level(&mix_hall, 2, 0) - 0.4).abs() < 1e-6);

    let mix_out = prepared.mix(&listener_at(Vec3::X * 12.0, AudioGeometryDimension::ThreeD, u32::MAX));
    assert_eq!(level(&mix_out, 1, 0), 0.0);
    assert!((level(&mix_out, 2, 0) - 1.0).abs() < 1e-6);
}

#[cfg(feature = "dimension-2d")]
#[test]
fn polygon_stack_depth_and_zero_alloc_for_complex_2d_and_3d_shapes() {
    let mut world = World::new();
    register_zone_overrides(&mut world);
    let bindings = world.resource::<AudioZoneBindings>().clone();

    let n = 512usize;
    let vertices: Vec<Vec2> = (0..n)
        .map(|i| {
            let angle = (i as f32 / n as f32) * std::f32::consts::TAU;
            let r = if i % 2 == 0 { 10.0 } else { 4.0 };
            Vec2::new(angle.cos() * r, angle.sin() * r)
        })
        .collect();
    let poly_shape = ZoneShape2D::polygon(vertices.to_script());
    let poly_geom = acacia_zone::ZoneGeometry2D::prepare(&poly_shape, Vec2::ZERO, 0.0, Vec2::ONE).unwrap();
    assert!(poly_geom.internal_traversal_depth() <= MAX_PARRY_STACK_DEPTH);

    let e_2d = world.spawn();
    world.add_component(e_2d, WorldTransform2D::default());
    world.add_component(
        e_2d,
        Zone2D::default()
            .with_shape(poly_shape)
            .unwrap()
            .with_priority(1)
            .with_blend_distance(2.0)
            .unwrap()
            .with_weight(1.0)
            .unwrap()
            .with_layers(ZoneLayerMask::ALL)
            .with_profile_handle(profile_handle(&bindings, send("poly", 1.0, 0xFF, 0.05))),
    );
    let _ = compile_world(
        &mut world,
        &PreparedAudioReverbZones::default(),
        &HashMap::new(),
        |_| Some(AudioBusId::from_raw(1)),
    )
    .unwrap();

    #[cfg(feature = "dimension-3d")]
    let hull_geom = {
        let mut points = Vec::new();
        for i in 0..16 {
            let theta = (i as f32 + 0.5) / 16.0 * std::f32::consts::PI;
            for j in 0..16 {
                let phi = j as f32 / 16.0 * std::f32::consts::TAU;
                points.push(Vec3::new(
                    theta.sin() * phi.cos() * 5.0,
                    theta.cos() * 5.0,
                    theta.sin() * phi.sin() * 5.0,
                ));
            }
        }
        acacia_zone::ZoneGeometry3D::prepare(
            &ZoneShape3D::convex_hull(points.to_script()),
            Vec3::ZERO,
            Quat::IDENTITY,
            Vec3::ONE,
        )
        .unwrap()
    };

    let mut buses = [None; MAX_REVERB_BUSES];
    buses[0] = Some(AudioBusId::from_raw(1));
    buses[1] = Some(AudioBusId::from_raw(2));

    let payload = |bus| RecordedAudioSendPayload {
        bus,
        layers: u32::MAX,
        listener_mask: 0xFF,
        weight: 1.0,
        blend_distance: 2.0,
        level: 1.0,
        fade_seconds: 0.05,
    };

    let recorded = RecordedAudioReverbZones {
        buses,
        soft_2d: vec![RecordedAudioSoftSend2D {
            priority: 1,
            geometry: poly_geom.to_placed(),
            send: payload(AudioBusId::from_raw(1)),
        }],
        rooms_2d: vec![RecordedAudioRoomSend2D {
            priority: 0,
            geometry: PlacedZone2D::Rect {
                translation: [0.0, 0.0],
                rotation: 0.0,
                half_extents: [2.0, 2.0],
            },
            send: Some(RecordedAudioSendPayload {
                blend_distance: 0.0,
                ..payload(AudioBusId::from_raw(2))
            }),
        }],
        #[cfg(feature = "dimension-3d")]
        soft_3d: vec![RecordedAudioSoftSend3D {
            priority: 1,
            geometry: hull_geom.to_placed(),
            send: payload(AudioBusId::from_raw(1)),
        }],
        #[cfg(feature = "dimension-3d")]
        rooms_3d: vec![RecordedAudioRoomSend3D {
            priority: 0,
            geometry: PlacedZone3D::Box {
                translation: [0.0, 0.0, 0.0],
                rotation: [0.0, 0.0, 0.0, 1.0],
                half_extents: [2.0, 2.0, 2.0],
            },
            send: Some(RecordedAudioSendPayload {
                blend_distance: 0.0,
                ..payload(AudioBusId::from_raw(2))
            }),
        }],
    };
    let mut prepared = PreparedAudioReverbZones::from_recorded(recorded).unwrap();
    let listeners_2d = listener_at(Vec3::new(3.0, 0.0, 0.0), AudioGeometryDimension::TwoD, u32::MAX);
    assert!(level(&prepared.mix(&listeners_2d), 1, 0) > 0.0);

    let (_, allocs_2d) = allocations_during(|| black_box(prepared.mix(&listeners_2d)));
    assert_eq!(allocs_2d, 0, "2D polygon mix must not allocate: {allocs_2d}");

    #[cfg(feature = "dimension-3d")]
    {
        let listeners_3d = listener_at(Vec3::new(1.0, 0.0, 0.0), AudioGeometryDimension::ThreeD, u32::MAX);
        assert!(level(&prepared.mix(&listeners_3d), 1, 0) > 0.0);
        let (_, allocs_3d) = allocations_during(|| black_box(prepared.mix(&listeners_3d)));
        assert_eq!(allocs_3d, 0, "3D convex hull mix must not allocate: {allocs_3d}");
    }
}
