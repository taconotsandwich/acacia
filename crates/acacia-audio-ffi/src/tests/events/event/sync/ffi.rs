use super::*;
use acacia_app::App;
use acacia_audio_clock::Fade;
use acacia_audio_device::AudioState;
use acacia_audio_event::{AudioEvents, AudioPlugin};
use acacia_audio_event_model::Timeline;
use acacia_audio_event_model::{AudioEventDefinition, Instrument, StealingMode};
use acacia_audio_mixer::{
    config::AudioConfig, event::automation::Automation, event::automation::AutomationTarget,
    event::bus_bindings::AudioBusBindings, event::bus_meters::AudioBusMeter,
};
use acacia_audio_mixer::{
    event::parameter::ParameterDefinition, event::parameter::ParameterFlags,
    event::parameter::ParameterKind,
};
use acacia_loader::AssetLoaderPlugin;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use std::sync::Arc;

#[test]
fn owner_scope_crosses_the_c_abi() {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_resource(AudioConfig::default());
    app.add_plugin(AudioPlugin::without_output());
    let mut events = AudioEvents::new(&app.world.resource::<AudioState>(), 8, 7).unwrap();
    let definition = AudioEventDefinition {
        listeners: None,
        time_stretch: Default::default(),
        concurrency: Vec::new(),
        effects: Vec::new(),
        sends: Vec::new(),
        modulators: Vec::new(),
        spatializer: None,
        name: "owner".into(),
        bus: "Master".into(),
        priority: 128,
        max_instances: 8,
        stealing: StealingMode::Oldest,
        instrument: Instrument::Single {
            clip: "tone".into(),
        },
        parameters: vec![ParameterDefinition {
            name: "gain".into(),
            kind: ParameterKind::Continuous {
                min: 0.0,
                max: 1.0,
                default: 1.0,
            },
            flags: ParameterFlags::OWNER,
        }],
        automation: Vec::new(),
        timeline: Timeline::default(),
        fade_in: Fade::NONE,
        fade_out: Fade::NONE,
    };
    let event = events.create(Arc::new(definition)).unwrap();
    app.add_resource(events);

    let name = b"gain";
    let mut owner = 0;
    let mut other = 0;
    enter_world(&mut app.world, |_| {
        assert_eq!(
            acacia_audio_sync_register_owner(Out::from(&mut owner)),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_audio_sync_set_owner_budget(0),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_audio_sync_set_owner_budget(1), StatusCode::Ok);
        assert_ne!(
            acacia_audio_sync_register_owner(Out::from(&mut other)),
            StatusCode::Ok
        );
        assert_eq!(other, 0);
        assert!(acacia_audio_sync_owner_live(owner));
        assert_eq!(
            acacia_audio_sync_set_event_owner(event.0, owner),
            StatusCode::Ok
        );

        // SAFETY: `name` holds 4 readable bytes.
        unsafe {
            assert_eq!(
                acacia_audio_sync_set_owner_parameter(owner, name.as_ptr(), 4, 0.25),
                StatusCode::Ok
            );
            assert_eq!(
                acacia_audio_sync_get_owner_parameter(owner, name.as_ptr(), 4),
                0.25
            );
            assert_eq!(
                acacia_audio_sync_clear_owner_parameter(owner, name.as_ptr(), 4),
                StatusCode::Ok
            );
            assert_eq!(
                acacia_audio_sync_get_owner_parameter(owner, name.as_ptr(), 4),
                1.0
            );
        }

        assert_eq!(acacia_audio_sync_release_owner(owner), StatusCode::Ok);
        assert!(!acacia_audio_sync_owner_live(owner));
        // A released owner reads the shared fallback; a name nothing declared does not resolve.
        // SAFETY: `name` and `b"none"` each hold 4 readable bytes.
        unsafe {
            assert_eq!(
                acacia_audio_sync_get_owner_parameter(owner, name.as_ptr(), 4),
                1.0
            );
            assert!(acacia_audio_sync_get_owner_parameter(owner, b"none".as_ptr(), 4).is_nan());
            assert_ne!(
                acacia_audio_sync_set_owner_parameter(owner, name.as_ptr(), 4, 0.5),
                StatusCode::Ok
            );
        }
    })
    .expect("no world is bound");
}

#[test]
fn state_groups_cross_the_c_abi() {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_resource(AudioConfig::default());
    app.add_plugin(AudioPlugin::without_output());
    let events = AudioEvents::new(&app.world.resource::<AudioState>(), 8, 7).unwrap();
    app.add_resource(events);

    let document =
        br#"{"name":"music","states":[{"name":"calm"},{"name":"fight"}],"default_state":"calm"}"#;
    let group = b"music";
    let read_state = || {
        let mut text = [0_u8; 16];
        // SAFETY: `group` holds 5 readable bytes and `text` 16 writable ones.
        let len = unsafe {
            acacia_audio_sync_get_state(group.as_ptr(), 5, text.as_mut_ptr(), text.len() as i32)
        };
        String::from_utf8(text[..len as usize].to_vec()).unwrap()
    };
    enter_world(&mut app.world, |_| {
        // SAFETY: every pointer passed below is readable for the length beside
        // it, and each null output comes with capacity 0.
        unsafe {
            let broken = b"{";
            assert_ne!(
                acacia_audio_sync_register_state_group(broken.as_ptr(), 1),
                StatusCode::Ok
            );
            assert_eq!(
                acacia_audio_sync_get_state(group.as_ptr(), 5, std::ptr::null_mut(), 0),
                -1
            );
            assert_eq!(
                acacia_audio_sync_register_state_group(document.as_ptr(), document.len() as i32),
                StatusCode::Ok
            );
            assert_eq!(read_state(), "calm");
            assert_eq!(
                acacia_audio_sync_set_state(group.as_ptr(), 5, b"fight".as_ptr(), 5),
                StatusCode::Ok
            );
            assert_eq!(read_state(), "fight");
            assert_ne!(
                acacia_audio_sync_set_state(group.as_ptr(), 5, b"none".as_ptr(), 4),
                StatusCode::Ok
            );
            assert_eq!(read_state(), "fight");
            assert_eq!(
                acacia_audio_sync_get_state_error(group.as_ptr(), 5, std::ptr::null_mut(), 0),
                0
            );
            assert_eq!(
                acacia_audio_sync_unregister_state_group(group.as_ptr(), 5),
                StatusCode::Ok
            );
            assert_eq!(
                acacia_audio_sync_get_state_error(group.as_ptr(), 5, std::ptr::null_mut(), 0),
                -1
            );
        }
    })
    .expect("no world is bound");
}

#[test]
fn bus_bindings_cross_the_c_abi() {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_resource(AudioConfig::default());
    app.add_plugin(AudioPlugin::without_output());
    let events = AudioEvents::new(&app.world.resource::<AudioState>(), 8, 7).unwrap();
    app.add_resource(events);

    let level = |flags| ParameterDefinition {
        name: "level".into(),
        kind: ParameterKind::Continuous {
            min: 0.0,
            max: 1.0,
            default: 0.5,
        },
        flags,
    };
    let document = serde_json::to_vec(&AudioBusBindings {
        parameters: vec![level(ParameterFlags::GLOBAL)],
        bindings: vec![
            Automation::new(
                "level",
                AutomationTarget::BusVolume {
                    bus: "Nowhere".into(),
                },
                vec![(0.0, 0.0), (1.0, 1.0)],
            )
            .unwrap(),
        ],
        ..Default::default()
    })
    .unwrap();
    let owner_scoped = serde_json::to_vec(&AudioBusBindings {
        parameters: vec![level(ParameterFlags::OWNER)],
        ..Default::default()
    })
    .unwrap();
    let read_error = |index: u32| {
        let mut text = [0_u8; 64];
        // SAFETY: `text` holds 64 writable bytes.
        let len = unsafe {
            acacia_audio_sync_get_bus_binding_error(index, text.as_mut_ptr(), text.len() as i32)
        };
        (len, text)
    };
    enter_world(&mut app.world, |_| {
        // SAFETY: every document pointer is readable for the length beside it.
        unsafe {
            assert_ne!(
                acacia_audio_sync_set_bus_bindings(b"{".as_ptr(), 1),
                StatusCode::Ok
            );
            assert_ne!(
                acacia_audio_sync_set_bus_bindings(
                    owner_scoped.as_ptr(),
                    owner_scoped.len() as i32
                ),
                StatusCode::Ok
            );
            assert_eq!(read_error(0).0, -1);
            assert_eq!(
                acacia_audio_sync_set_bus_bindings(document.as_ptr(), document.len() as i32),
                StatusCode::Ok
            );
        }
        assert_eq!(read_error(0).0, 0);
    })
    .expect("no world is bound");
    app.update();
    let (len, text) = enter_world(&mut app.world, |_| read_error(0)).expect("no world is bound");
    assert!(len > 0);
    let error = String::from_utf8_lossy(&text[..(len as usize).min(text.len())]);
    assert!(error.contains("Nowhere"), "{error}");
}

#[test]
fn bus_meter_errors_cross_the_c_abi() {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_resource(AudioConfig::default());
    app.add_plugin(AudioPlugin::without_output());
    let events = AudioEvents::new(&app.world.resource::<AudioState>(), 8, 7).unwrap();
    app.add_resource(events);

    let document = serde_json::to_vec(&AudioBusBindings {
        parameters: vec![ParameterDefinition {
            name: "loudness".into(),
            kind: ParameterKind::Continuous {
                min: -100.0,
                max: 0.0,
                default: -100.0,
            },
            flags: ParameterFlags::GLOBAL,
        }],
        meters: vec![AudioBusMeter {
            bus: "Nowhere".into(),
            parameter: "loudness".into(),
            envelope: Default::default(),
        }],
        ..Default::default()
    })
    .unwrap();
    let read_error = |index: u32| {
        let mut text = [0_u8; 64];
        // SAFETY: `text` holds 64 writable bytes.
        let len = unsafe {
            acacia_audio_sync_get_bus_meter_error(index, text.as_mut_ptr(), text.len() as i32)
        };
        (len, text)
    };
    enter_world(&mut app.world, |_| {
        assert_eq!(read_error(0).0, -1);
        // SAFETY: `document` is readable for its length.
        unsafe {
            assert_eq!(
                acacia_audio_sync_set_bus_bindings(document.as_ptr(), document.len() as i32),
                StatusCode::Ok
            );
        }
        assert_eq!(read_error(0).0, 0);
    })
    .expect("no world is bound");
    app.update();
    let (len, text) = enter_world(&mut app.world, |_| read_error(0)).expect("no world is bound");
    assert!(len > 0);
    let error = String::from_utf8_lossy(&text[..(len as usize).min(text.len())]);
    assert!(error.contains("Nowhere"), "{error}");
}
