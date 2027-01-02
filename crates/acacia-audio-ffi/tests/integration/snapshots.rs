use super::support::{audio_world, make_audio_handle};
use acacia_audio::{AudioBusId, AudioMixer, AudioSnapshot};
use acacia_audio_effects::CurveShape;
use acacia_audio_ffi::*;
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;
use acacia_core::AssetId;
use acacia_loader::{Handle, UntypedHandle};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::assets::{alloc_asset_handle, release_asset_handle};
use acacia_scripting_core::ffi::world_ptr::enter_world;

fn asset() -> u64 {
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(
        &handle,
        AudioSnapshot {
            name: "水中".into(),
            priority: 1,
            bus_volumes: vec![("Master".into(), -12.0)],
            effect_params: vec![],
            fade_in_seconds: 2.0,
            fade_out_seconds: 3.0,
        },
    );
    alloc_asset_handle(UntypedHandle::from_typed(&handle))
}

#[test]
fn snapshot_registration_retains_data_and_named_controls_apply_fade_overrides() {
    let (mut world, rx) = audio_world();
    let name = enter_world(&mut world, |_| {
        let handle = asset();
        let name = "水中";
        // SAFETY: `bytes` is writable and `name` readable for the lengths
        // passed with them.
        unsafe {
            let mut bytes = [0; 6];
            assert_eq!(acacia_audio_snapshot_get_name(handle, bytes.as_mut_ptr(), 6), 6);
            assert_eq!(std::str::from_utf8(&bytes).unwrap(), name);
            assert_eq!(acacia_audio_snapshot_get_fade_in(handle), 2.0);
            assert_eq!(acacia_audio_snapshot_get_fade_out(handle), 3.0);
            assert_eq!(acacia_audio_snapshot_register(handle), StatusCode::Ok);
            release_asset_handle(handle).unwrap();
            assert!(acacia_audio_snapshot_get_fade_in(handle).is_nan());
            assert_eq!(acacia_audio_snapshot_is_active(name.as_ptr(), 6), 0);
            assert_eq!(acacia_audio_snapshot_activate(name.as_ptr(), 6, 500, 3), StatusCode::Ok);
            assert_eq!(acacia_audio_snapshot_is_active(name.as_ptr(), 6), 1);
        }
        name
    })
    .expect("no world is bound");
    world.resource_mut::<AudioMixer>().update_snapshots().unwrap();
    let acacia_audio::AudioCommand::SetBusSnapshot { bus, mix } = rx.recv().unwrap() else {
        panic!("snapshot ramp");
    };
    assert_eq!(bus, AudioBusId::MASTER);
    let ramp = &mix.layers()[0].ramps[0];
    assert_eq!(ramp.duration_samples, 24_000);
    assert_eq!(ramp.shape, CurveShape::SCurve);
    assert_eq!(ramp.to_weight, 1.0);
    assert_eq!(mix.layers()[0].volume_db, -12.0);
    // SAFETY: each name points at its own bytes for the length passed with
    // it, and the null name comes with length 0.
    enter_world(&mut world, |_| unsafe {
        assert_eq!(
            acacia_audio_snapshot_deactivate(name.as_ptr(), 6, 0, 7),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_audio_snapshot_is_active(name.as_ptr(), 6), 1);
        assert_eq!(acacia_audio_snapshot_deactivate(name.as_ptr(), 6, 0, 0), StatusCode::Ok);
        assert_eq!(acacia_audio_snapshot_is_active(name.as_ptr(), 6), 0);
        assert_eq!(
            acacia_audio_snapshot_activate(b"unknown".as_ptr(), 7, 0, 0),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_audio_snapshot_is_active(b"unknown".as_ptr(), 7), 0);
        assert_eq!(
            acacia_audio_snapshot_activate(std::ptr::null(), 0, 0, 0),
            StatusCode::InvalidArgument
        );
    })
    .expect("no world is bound");
    assert_eq!(
        world.resource::<AudioMixer>().snapshot(name).unwrap().fade_in_seconds,
        2.0
    );
    assert_eq!(
        // SAFETY: `name` is a `&str` of 6 UTF-8 bytes, readable for the length 6 passed with it.
        unsafe { acacia_audio_snapshot_is_active(name.as_ptr(), 6) },
        255
    );
}

#[test]
fn shape_255_blends_over_the_authored_fades() {
    let (mut world, rx) = audio_world();
    let name = "水中";
    for (activate, samples, weight) in [(true, 96_000, 1.0), (false, 144_000, 0.0)] {
        enter_world(&mut world, |_| {
            // SAFETY: `name` is readable for the 6 bytes passed with it.
            let status = unsafe {
                if activate {
                    assert_eq!(acacia_audio_snapshot_register(asset()), StatusCode::Ok);
                    acacia_audio_snapshot_activate(name.as_ptr(), 6, 0, 255)
                } else {
                    acacia_audio_snapshot_deactivate(name.as_ptr(), 6, 0, 255)
                }
            };
            assert_eq!(status, StatusCode::Ok);
        })
        .expect("no world is bound");
        world.resource_mut::<AudioMixer>().update_snapshots().unwrap();
        let acacia_audio::AudioCommand::SetBusSnapshot { mix, .. } = rx.recv().unwrap() else {
            panic!("snapshot ramp");
        };
        let ramp = mix.layers()[0].ramps.last().unwrap();
        assert_eq!((ramp.duration_samples, ramp.to_weight), (samples, weight));
    }
}

#[test]
fn snapshot_registration_rejects_wrong_assets_without_mutating_the_registry() {
    let (mut world, _rx) = audio_world();
    enter_world(&mut world, |_| {
        let wrong = make_audio_handle();
        for handle in [0, wrong, u64::MAX] {
            assert_eq!(acacia_audio_snapshot_register(handle), StatusCode::InvalidArgument);
            assert_eq!(
                // SAFETY: a null output with capacity 0 is an empty buffer, which the export
                // never writes.
                unsafe { acacia_audio_snapshot_get_name(handle, std::ptr::null_mut(), 0) },
                -1
            );
        }
        release_asset_handle(wrong).unwrap();
    })
    .expect("no world is bound");
    assert!(world.resource::<AudioMixer>().snapshot("水中").is_none());
}
