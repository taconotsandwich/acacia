use super::support::{audio_world, audio_world_with_queue_capacity, make_audio_handle, play};
use acacia_audio_ffi::conversions::IntoFfi;
use acacia_audio_ffi::ffi_types::FfiAudioReverbZone;
use acacia_audio_ffi::*;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::assets::release_asset_handle;
use acacia_scripting_core::ffi::world_ptr::enter_world;

fn zone() -> FfiAudioReverbZone {
    acacia_audio::ReverbZone {
        bounds: acacia_audio::ReverbZoneBounds::Box {
            center: glam::Vec3::new(1.0, -2.0, 3.0),
            half_extents: glam::Vec3::new(2.0, 3.0, 4.0),
            rotation: glam::Quat::from_rotation_z(0.5),
        },
        level: 0.7,
        fade_seconds: 0.25,
        priority: -300,
        listener_mask: 0x80,
        ..Default::default()
    }
    .into_ffi()
}

/// List the reverb zone IDs into `ids`, the count into `count`.
fn list(ids: &mut [u64], count: &mut u32) -> StatusCode {
    // SAFETY: `ids` is writable for its length.
    unsafe { acacia_audio_reverb_zone_list(ids.as_mut_ptr(), ids.len() as u32, Out::from(count)) }
}

#[test]
fn reverb_zones_ffi_round_trip_list_and_preserve_values_on_failed_edits() {
    let (mut world, rx) = audio_world_with_queue_capacity(1);
    rx.try_iter().for_each(drop);
    enter_world(&mut world, |_| {
        let mut id = 0;
        assert_eq!(
            acacia_audio_reverb_zone_create(Some(&zone()), Out::from(&mut id)),
            StatusCode::Ok
        );
        assert_ne!(id, 0);
        let mut copy = IntoFfi::into_ffi(acacia_audio::ReverbZone::default());
        assert_eq!(
            acacia_audio_reverb_zone_get(id, Out::from(&mut copy)),
            StatusCode::Ok
        );
        assert_eq!(copy, zone());
        let mut refused = 123;
        assert_eq!(
            acacia_audio_reverb_zone_create(Some(&zone()), Out::from(&mut refused)),
            StatusCode::PoolFull
        );
        assert_eq!(refused, 123);
        assert_eq!(
            acacia_audio_reverb_zone_set(
                id,
                Some(&FfiAudioReverbZone {
                    level: 0.2,
                    ..zone()
                })
            ),
            StatusCode::PoolFull
        );
        assert_eq!(acacia_audio_reverb_zone_remove(id), StatusCode::PoolFull);
        assert_eq!(
            acacia_audio_reverb_zone_get(id, Out::from(&mut copy)),
            StatusCode::Ok
        );
        assert_eq!(copy, zone());
        let mut count = 0;
        // SAFETY: capacity 0 makes this a count query; nothing is written to `ids`.
        let status = unsafe {
            acacia_audio_reverb_zone_list(std::ptr::null_mut(), 0, Out::from(&mut count))
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(count, 1);
        let mut ids = [999; 2];
        assert_eq!(list(&mut ids, &mut count), StatusCode::Ok);
        assert_eq!((ids, count), ([id, 999], 1));
        rx.recv().unwrap();
        let mut second = 0;
        assert_eq!(
            acacia_audio_reverb_zone_create(Some(&zone()), Out::from(&mut second)),
            StatusCode::Ok
        );
        count = 99;
        assert_eq!(list(&mut ids[..1], &mut count), StatusCode::InvalidArgument);
        assert_eq!((ids, count), ([id, 999], 99));
        rx.recv().unwrap();
        assert_eq!(acacia_audio_reverb_zone_remove(id), StatusCode::Ok);
        copy.level = 0.123;
        assert_eq!(
            acacia_audio_reverb_zone_get(id, Out::from(&mut copy)),
            StatusCode::InvalidArgument
        );
        assert_eq!(copy.level, 0.123);
        assert_ne!(id, second);
    })
    .expect("no world is bound");
}

#[test]
fn reverb_zones_ffi_validate_shapes_pointers_and_voice_levels() {
    let (mut world, rx) = audio_world();
    rx.try_iter().for_each(drop);
    enter_world(&mut world, |_| {
        let asset = make_audio_handle();
        let mut id = 345;
        for invalid in [
            FfiAudioReverbZone { shape: 2, ..zone() },
            FfiAudioReverbZone {
                enabled: 2,
                ..zone()
            },
            FfiAudioReverbZone {
                size_y: 0.0,
                ..zone()
            },
            FfiAudioReverbZone {
                center_x: f32::NAN,
                ..zone()
            },
            FfiAudioReverbZone {
                fade_seconds: f32::INFINITY,
                ..zone()
            },
        ] {
            assert_eq!(
                acacia_audio_reverb_zone_create(Some(&invalid), Out::from(&mut id)),
                StatusCode::InvalidArgument
            );
            assert_eq!(id, 345);
        }
        assert_eq!(
            acacia_audio_reverb_zone_create(Some(&zone()), Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_reverb_zone_set(1, None),
            StatusCode::InvalidArgument
        );
        // SAFETY: a null `ids` with capacity 1 is refused before any write.
        let status =
            unsafe { acacia_audio_reverb_zone_list(std::ptr::null_mut(), 1, Out::from(&mut 0)) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert!(rx.is_empty());
        let voice = play(asset, None).unwrap();
        rx.recv().unwrap();
        let mut level = 77.0;
        assert_eq!(
            acacia_audio_voice_get_reverb_level(voice, Out::from(&mut level)),
            StatusCode::Ok
        );
        assert_eq!(level, 1.0);
        assert_eq!(
            acacia_audio_voice_set_reverb_level(voice, 0.25),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_audio_voice_get_reverb_level(voice, Out::from(&mut level)),
            StatusCode::Ok
        );
        assert_eq!(level, 0.25);
        rx.recv().unwrap();
        assert_eq!(
            acacia_audio_voice_set_reverb_level(voice, -1.0),
            StatusCode::InvalidArgument
        );
        assert_ne!(
            acacia_audio_voice_get_reverb_level(u32::MAX, Out::from(&mut level)),
            StatusCode::Ok
        );
        assert_eq!(level, 0.25);
        assert_eq!(
            acacia_audio_voice_get_reverb_level(voice, Out::null()),
            StatusCode::InvalidArgument
        );
        assert!(rx.is_empty());
        release_asset_handle(asset).unwrap();
    })
    .expect("no world is bound");
}
