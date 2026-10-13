use acacia_audio::config::VcaConfig;
use acacia_audio::ffi::*;
use acacia_audio::{AudioConfig, AudioMixer, AudioState, BusConfig, Fade};
use acacia_ecs::World;
use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
use acacia_scripting_core::{FfiAudioBusInfo, FfiAudioBusMeter, StatusCode};

#[test]
fn discovers_sparse_bus_ids_hierarchy_unicode_names_and_vcas() {
    let config = AudioConfig {
        buses: vec![
            BusConfig {
                name: "音楽".into(),
                id: Some(42),
                vca: Some("全体".into()),
                ..Default::default()
            },
            BusConfig {
                name: "音楽/Ambient".into(),
                id: Some(701),
                ..Default::default()
            },
        ],
        vcas: vec![VcaConfig {
            name: "全体".into(),
            volume_db: 0.0,
        }],
        ..Default::default()
    };
    let (tx, rx) = crossbeam_channel::bounded(1);
    let audio = AudioState::new(tx, &config);
    let mut world = World::new();
    world.insert_resource(AudioMixer::new(&audio, &config).unwrap());
    set_world_ptr(&mut world);
    unsafe {
        assert_eq!(acacia_audio_mixer_get_bus_count(), 3);
        let mut id = u32::MAX;
        assert_eq!(acacia_audio_mixer_get_bus_at(2, &mut id), StatusCode::Ok);
        assert_eq!(id, 701);
        assert_eq!(
            acacia_audio_mixer_get_bus_at(3, &mut id),
            StatusCode::InvalidArgument
        );
        assert_eq!(id, 701);
        let mut info = FfiAudioBusInfo {
            id: 0,
            parent: 0,
            vca: 0,
            flags: 0,
        };
        assert_eq!(
            acacia_audio_mixer_get_bus_info(701, &mut info),
            StatusCode::Ok
        );
        assert_eq!((info.id, info.parent, info.flags), (701, 42, 1));
        assert_eq!(
            acacia_audio_mixer_get_bus_info(42, &mut info),
            StatusCode::Ok
        );
        assert_eq!((info.parent, info.vca, info.flags), (0, 0, 3));
        assert_eq!(
            acacia_audio_mixer_get_bus_info(0, &mut info),
            StatusCode::Ok
        );
        assert_eq!(info.flags, 0);
        assert_eq!(
            acacia_audio_mixer_find_bus("音楽".as_ptr(), 6, &mut id),
            StatusCode::Ok
        );
        assert_eq!(id, 42);
        let mut bytes = [0xCC; 8];
        assert_eq!(
            acacia_audio_mixer_get_bus_path(42, bytes.as_mut_ptr(), 3),
            6
        );
        assert_eq!(bytes, [0xCC; 8]);
        assert_eq!(
            acacia_audio_mixer_get_bus_path(42, bytes.as_mut_ptr(), 8),
            6
        );
        assert_eq!(&bytes[..6], "音楽".as_bytes());
        assert_eq!(&bytes[6..], &[0xCC; 2]);
        assert_eq!(acacia_audio_vca_count(), 1);
        assert_eq!(
            acacia_audio_vca_find("全体".as_ptr(), 6, &mut id),
            StatusCode::Ok
        );
        assert_eq!(id, 0);
        assert_eq!(acacia_audio_vca_get_name(0, bytes.as_mut_ptr(), 8), 6);
        assert_eq!(&bytes[..6], "全体".as_bytes());
        assert_eq!(acacia_audio_vca_set_volume(0, 0.5, 200, 2), StatusCode::Ok);
        assert_eq!(acacia_audio_vca_get_volume(0), 0.5);
        assert_eq!(
            acacia_audio_vca_set_volume(0, 0.25, 0, 0),
            StatusCode::PoolFull
        );
        assert_eq!(acacia_audio_vca_get_volume(0), 0.5);
        let acacia_audio::AudioCommand::SetVcaVolume { vca, volume, fade } = rx.try_recv().unwrap()
        else {
            panic!("expected VCA command")
        };
        assert_eq!((vca, volume, fade), (0, 0.5, Fade::ease_out(0.2)));
        let mut meter = FfiAudioBusMeter {
            channels: 0,
            peak: [0.0; 8],
            rms: [0.0; 8],
        };
        assert_eq!(
            acacia_audio_mixer_get_bus_meter(42, &mut meter),
            StatusCode::Ok
        );
        assert_eq!(meter.peak, [0.0; 8]);
        assert_eq!(meter.rms, [0.0; 8]);
        assert_eq!(
            acacia_audio_mixer_get_bus_meter(1, &mut meter),
            StatusCode::InvalidArgument
        );
    }
    clear_world_ptr();
}

#[test]
fn discovery_reports_missing_resources_and_rejects_invalid_pointer_arguments() {
    clear_world_ptr();
    let mut id = 72;
    assert_eq!(acacia_audio_mixer_get_bus_count(), -1);
    assert_eq!(acacia_audio_vca_count(), -1);
    assert!(acacia_audio_vca_get_volume(0).is_nan());
    unsafe {
        assert_eq!(
            acacia_audio_mixer_get_bus_at(0, &mut id),
            StatusCode::InternalError
        );
        assert_eq!(id, 72);
        assert_eq!(
            acacia_audio_mixer_find_bus(std::ptr::null(), 1, &mut id),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_vca_find([0xFF].as_ptr(), 1, &mut id),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_mixer_get_bus_info(0, std::ptr::null_mut()),
            StatusCode::InvalidArgument
        );
    }
}
