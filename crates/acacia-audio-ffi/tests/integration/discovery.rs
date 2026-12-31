use super::support::{kept, written};
use acacia_audio::{AudioBusConfig, AudioFade, AudioMixer, AudioMixerSettings, engine::AudioState};
use acacia_audio_ffi::ffi_types::{FfiAudioBusInfo, FfiAudioBusMeter};
use acacia_audio_ffi::*;
use acacia_audio_mixer::config::AudioVcaConfig;
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;
use acacia_ecs::World;
use acacia_ffi_abi::Out;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;

/// The info `acacia_audio_mixer_get_bus_info` writes for `bus`.
fn bus_info(bus: u32) -> FfiAudioBusInfo {
    let blank = FfiAudioBusInfo {
        id: u32::MAX,
        parent: u32::MAX,
        vca: u32::MAX,
        flags: u8::MAX,
    };
    let (status, info) = kept(blank, |out| acacia_audio_mixer_get_bus_info(bus, out));
    assert_eq!(status, StatusCode::Ok);
    info
}

#[test]
fn discovers_sparse_bus_ids_hierarchy_unicode_names_and_vcas() {
    let config = AudioMixerSettings {
        buses: vec![
            AudioBusConfig {
                name: "音楽".into(),
                id: Some(42),
                vca: Some("全体".into()),
                ..Default::default()
            },
            AudioBusConfig {
                name: "音楽/Ambient".into(),
                id: Some(701),
                ..Default::default()
            },
        ],
        vcas: vec![AudioVcaConfig {
            name: "全体".into(),
            volume_db: 0.0,
        }],
        ..Default::default()
    };
    let (tx, rx) = crossbeam_channel::bounded(1);
    let audio = AudioState::new(tx, &config);
    let mut world = World::new();
    world.insert_resource(AudioMixer::new(audio.mixer_parts(), &config).unwrap());
    enter_world(&mut world, |_| {
        assert_eq!(acacia_audio_mixer_get_bus_count(), 3);
        assert_eq!(written(|out| acacia_audio_mixer_get_bus_at(2, out)), Ok(701));
        assert_eq!(
            kept(701, |out| acacia_audio_mixer_get_bus_at(3, out)),
            (StatusCode::InvalidArgument, 701)
        );
        let info = bus_info(701);
        assert_eq!((info.id, info.parent, info.flags), (701, 42, 1));
        let info = bus_info(42);
        assert_eq!((info.parent, info.vca, info.flags), (0, 0, 3));
        let info = bus_info(0);
        assert_eq!(info.flags, 0);
        assert_eq!(
            written(|out| {
                // SAFETY: the path points at its own UTF-8 bytes.
                unsafe { acacia_audio_mixer_find_bus("音楽".as_ptr(), 6, out) }
            }),
            Ok(42)
        );
        let mut bytes = [0xCC; 8];
        assert_eq!(
            // SAFETY: `bytes` is a live 8-byte array, so it is writable for the capacity 3
            // passed with it.
            unsafe { acacia_audio_mixer_get_bus_path(42, bytes.as_mut_ptr(), 3) },
            6
        );
        assert_eq!(bytes, [0xCC; 8]);
        assert_eq!(
            // SAFETY: `bytes` is a live 8-byte array, writable for the capacity 8 passed with it.
            unsafe { acacia_audio_mixer_get_bus_path(42, bytes.as_mut_ptr(), 8) },
            6
        );
        assert_eq!(&bytes[..6], "音楽".as_bytes());
        assert_eq!(&bytes[6..], &[0xCC; 2]);
        assert_eq!(
            // SAFETY: `bytes` is a live 8-byte array, and the export refuses the negative
            // capacity before it writes anything.
            unsafe { acacia_audio_mixer_get_bus_path(42, bytes.as_mut_ptr(), -1) },
            -1
        );
        assert_eq!(peek_last_error(), "out: negative length -1");
        assert_eq!(acacia_audio_vca_count(), 1);
        assert_eq!(
            written(|out| {
                // SAFETY: the name points at its own UTF-8 bytes.
                unsafe { acacia_audio_vca_find("全体".as_ptr(), 6, out) }
            }),
            Ok(0)
        );
        assert_eq!(
            // SAFETY: `bytes` is a live 8-byte array, writable for the capacity 8 passed with it.
            unsafe { acacia_audio_vca_get_name(0, bytes.as_mut_ptr(), 8) },
            6
        );
        assert_eq!(&bytes[..6], "全体".as_bytes());
        assert_eq!(acacia_audio_vca_set_volume(0, 0.5, 200, 2), StatusCode::Ok);
        assert_eq!(acacia_audio_vca_get_volume(0), 0.5);
        assert_eq!(acacia_audio_vca_set_volume(0, 0.25, 0, 0), StatusCode::PoolFull);
        assert_eq!(acacia_audio_vca_get_volume(0), 0.5);
        let acacia_audio::AudioCommand::SetVcaVolume { vca, volume, fade } = rx.try_recv().unwrap() else {
            panic!("expected VCA command")
        };
        assert_eq!((vca, volume, fade), (0, 0.5, AudioFade::ease_out(0.2)));
        let blank_meter = FfiAudioBusMeter {
            channels: u32::MAX,
            peak: [1.0; 64],
            rms: [1.0; 64],
        };
        let (status, meter) = kept(blank_meter, |out| acacia_audio_mixer_get_bus_meter(42, out));
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(meter.peak, [0.0; 64]);
        assert_eq!(meter.rms, [0.0; 64]);
        assert_eq!(
            kept(blank_meter, |out| acacia_audio_mixer_get_bus_meter(1, out)).0,
            StatusCode::InvalidArgument
        );
    })
    .expect("no world is bound");
}

#[test]
fn discovery_reports_missing_resources_and_rejects_invalid_pointer_arguments() {
    assert_eq!(acacia_audio_mixer_get_bus_count(), -1);
    assert_eq!(acacia_audio_vca_count(), -1);
    assert!(acacia_audio_vca_get_volume(0).is_nan());
    assert_eq!(
        kept(72, |out| acacia_audio_mixer_get_bus_at(0, out)),
        (StatusCode::InternalError, 72)
    );
    assert_eq!(
        kept(72, |out| {
            // SAFETY: a null path is rejected before any read.
            unsafe { acacia_audio_mixer_find_bus(std::ptr::null(), 1, out) }
        }),
        (StatusCode::InvalidArgument, 72)
    );
    assert_eq!(peek_last_error(), "path: null pointer with length 1");
    assert_eq!(
        kept(72, |out| {
            // SAFETY: the name points at its own single byte.
            unsafe { acacia_audio_vca_find([0xFF].as_ptr(), 1, out) }
        }),
        (StatusCode::InvalidArgument, 72)
    );
    assert_eq!(peek_last_error(), "name: invalid UTF-8 at byte 0");
    assert_eq!(
        acacia_audio_mixer_get_bus_info(0, Out::null()),
        StatusCode::InvalidArgument
    );
    assert_eq!(peek_last_error(), "out: null pointer");
}
