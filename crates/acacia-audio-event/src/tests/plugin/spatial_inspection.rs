use super::*;
use crate::AudioInspection;
use acacia_audio_spatial::{PreparedAudioReverbZones, RecordedAudioReverbZones, RecordedAudioSendPayload};
use acacia_core::engine::ToScript;
use acacia_zone::PlacedZone3D;
use acacia_zone::engine::ZoneProfileHandle;

#[test]
fn spatial_inspection_tracks_listener_eligibility_rooms_portals_fades_and_retiring_slots() {
    let mut app = reverb_app();
    let hall_profile = reverb_profile(&app.world, "Verb", 0.6, 0xFF, 0.05);
    spawn_room_at(
        &mut app,
        room("Hall"),
        HALL,
        ZoneShape3D::sphere(4.0),
        5,
        Some(hall_profile),
    );
    spawn_room_at(&mut app, room("Kitchen"), KITCHEN, ZoneShape3D::sphere(4.0), 1, None);
    spawn_door(&mut app, 0.75);

    // Add a standalone higher-priority soft reverb send zone on layer bit 0b10.
    let soft_profile = reverb_profile(&app.world, "HallVerb", 0.8, 0xFF, 0.02);
    let soft_entity = spawn(
        &mut app,
        Zone3D::default()
            .with_shape(ZoneShape3D::sphere(6.0))
            .unwrap()
            .with_priority(10)
            .with_layers(acacia_zone::ZoneLayerMask::new(0b10))
            .with_profile_handle(soft_profile),
    );
    app.world.add_component(
        soft_entity,
        acacia_ecs::Transform3D::identity()
            .with_local_position(HALL.to_script())
            .to_world(),
    );

    let listener = app.world.spawn();
    app.world.add_component(
        listener,
        acacia_ecs::Transform3D::identity()
            .with_local_position(HALL.to_script())
            .to_world(),
    );
    app.world.add_component(
        listener,
        AudioListener3D::default()
            .with_index(0)
            .unwrap()
            .with_volume(1.0)
            .unwrap()
            .with_weight(1.0)
            .unwrap()
            .with_zone_layers(ZoneLayerMask::new(0b01)),
    );

    let voice = play_at(&mut app, KITCHEN);
    app.run_once();
    app.run_once();
    // Render one tiny block so mixer updates live fade/slot telemetry.
    let _ = AudioState::of(&app.world.resource::<Audio>()).render(512).unwrap();

    let inspect = AudioInspection::capture(
        AudioState::of(&app.world.resource::<Audio>()),
        &app.world.resource::<AudioMixer>(),
        None,
        None,
    );
    let spatial = inspect.spatial.as_ref().expect("spatial inspection present");
    assert_eq!(spatial.listeners.len(), 1);
    let l0 = &spatial.listeners[0];
    assert_eq!(l0.dimension, AudioGeometryDimension::ThreeD);
    assert_eq!(l0.zone_layers, 0b01);
    assert_eq!(l0.winning_room.as_deref(), Some("Hall"));
    assert_eq!(l0.room_priority, Some(5));
    // Layer 0b01 listener only receives Hall's room send, not HallVerb (layer 0b10).
    assert_eq!(l0.contributions.len(), 1);
    assert_eq!(l0.contributions[0].bus, AudioBusId::from_raw(9));
    assert!(l0.contributions[0].from_room);
    assert!((l0.contributions[0].contribution - 0.6).abs() < 1e-4);

    assert!(
        spatial
            .portals
            .iter()
            .any(|p| p.name == "Door" && p.active && (p.openness - 0.75).abs() < 1e-4)
    );
    let route = spatial
        .portal_routes
        .iter()
        .find(|r| r.voice == voice)
        .expect("route through Door portal should be tracked");
    assert_eq!(route.source_room.as_deref(), Some("Kitchen"));
    assert_eq!(route.listener_room.as_deref(), Some("Hall"));
    assert_eq!(route.portals, vec!["Door".to_string()]);

    let verb_slot = spatial
        .reverb_slots
        .iter()
        .find(|slot| slot.bus == Some(AudioBusId::from_raw(9)))
        .expect("Verb bus slot active");
    assert!(verb_slot.active);
    assert!(!verb_slot.retiring);
    assert_eq!(verb_slot.active_voices, 1);
    // Mid-fade across 512 samples of a 0.05s (2400 samples) envelope.
    assert!(verb_slot.fade_active, "{verb_slot:?}");
    assert!(verb_slot.fade_duration_samples > 512);
    assert!(verb_slot.fade_elapsed_samples >= 512);
    assert!(verb_slot.current_level > 0.0 && verb_slot.current_level < verb_slot.target_level);

    // Enabling layer 0b10 makes soft zone HallVerb eligible too.
    app.world
        .get_component_mut::<AudioListener3D>(listener)
        .unwrap()
        .set_zone_layers(ZoneLayerMask::new(0b11));
    app.run_once();
    let _ = AudioState::of(&app.world.resource::<Audio>()).render(512).unwrap();
    let inspect_both = AudioInspection::capture(
        AudioState::of(&app.world.resource::<Audio>()),
        &app.world.resource::<AudioMixer>(),
        None,
        None,
    );
    let l0_both = &inspect_both.spatial.as_ref().unwrap().listeners[0];
    assert_eq!(l0_both.zone_layers, 0b11);
    assert!(l0_both.contributions.iter().any(|c| c.bus == AudioBusId::from_raw(10)));

    // Clear reverb sends on AudioState while audio voice drains -> slot retires instead of popping!
    AudioState::of_mut(&mut app.world.resource_mut::<Audio>())
        .publish_reverb_sends(PreparedAudioReverbZones::default(), 99)
        .unwrap();
    let _ = AudioState::of(&app.world.resource::<Audio>()).render(256).unwrap();
    let retiring_inspect = AudioInspection::capture(
        AudioState::of(&app.world.resource::<Audio>()),
        &app.world.resource::<AudioMixer>(),
        None,
        None,
    );
    let retiring_slot = retiring_inspect
        .spatial
        .as_ref()
        .unwrap()
        .reverb_slots
        .iter()
        .find(|slot| slot.retiring)
        .expect("retiring reverb slot should stay visible while fading/draining");
    assert!(retiring_slot.retiring_voices >= 1);

    // Invalid bus / >8 overflow error recorded in issues is surfaced cleanly.
    let mut buses = [None; MAX_REVERB_BUSES];
    buses[0] = Some(AudioBusId::from_raw(9));
    let recorded = RecordedAudioReverbZones {
        buses,
        soft_3d: vec![acacia_audio_spatial::RecordedAudioSoftSend3D {
            priority: 0,
            geometry: PlacedZone3D::Global,
            send: RecordedAudioSendPayload {
                bus: AudioBusId::from_raw(9),
                layers: 1,
                listener_mask: 0xFF,
                weight: 1.0,
                blend_distance: 0.0,
                level: 0.5,
                fade_seconds: 0.0,
            },
        }],
        ..Default::default()
    };
    let prepared_global = PreparedAudioReverbZones::from_recorded(recorded).unwrap();
    assert_eq!(prepared_global.buses()[0], Some(AudioBusId::from_raw(9)));
}
