use super::*;
use crate::conversions::IntoFfi;
use acacia_app::App;
use acacia_audio_device::{Audio, AudioState};
use acacia_audio_event::AudioPlugin;
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_audio_mixer::schema::output::AmbisonicOrder;
use acacia_core::Vector3;
use acacia_loader::AssetLoaderPlugin;
use acacia_scripting_core::ffi::world_ptr::enter_world;

fn app() -> App {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_resource(AudioMixerSettings::default());
    app.add_plugin(AudioPlugin::without_output());
    app
}

#[test]
fn a_secondary_output_crosses_the_c_abi() {
    let mut app = app();
    let name = b"radio";
    let bus = b"Music";
    let open = |backend: u8| {
        // SAFETY: `name` and `bus` are live slices of their lengths, and the
        // null device has length 0.
        unsafe {
            acacia_audio_output_open_secondary(
                name.as_ptr(),
                name.len() as i32,
                bus.as_ptr(),
                bus.len() as i32,
                std::ptr::null(),
                0,
                backend,
                -6.0,
            )
        }
    };
    let close = || {
        let mut closed = 2;
        // SAFETY: `name` is a live slice of `name.len()` readable bytes.
        let status =
            unsafe { acacia_audio_output_close_secondary(name.as_ptr(), name.len() as i32, Out::from(&mut closed)) };
        (status, closed)
    };
    enter_world(&mut app.world, |scope| {
        assert_eq!(open(254), StatusCode::InvalidArgument);
        assert_eq!(open(255), StatusCode::Ok);
        assert_eq!(open(255), StatusCode::InvalidArgument);
        // SAFETY: `name` is a live slice of `name.len()` readable bytes.
        let volume = unsafe { acacia_audio_output_set_secondary_volume(name.as_ptr(), name.len() as i32, -3.0) };
        assert_eq!(volume, StatusCode::Ok);
        let volume_db = scope.with_mut(|world| {
            AudioState::of(&world.resource::<Audio>())
                .secondary_output_config("radio")
                .unwrap()
                .volume_db
        });
        assert_eq!(volume_db, -3.0);
        assert_eq!(close(), (StatusCode::Ok, 1));
        assert_eq!(close(), (StatusCode::Ok, 0));
    })
    .expect("no world is bound");
}

#[test]
fn a_haptic_bus_crosses_the_c_abi() {
    let mut app = app();
    let bus = b"Music";
    let start = |device: u32, low: f32| {
        // SAFETY: `bus` is a live slice of `bus.len()` readable bytes.
        unsafe { acacia_audio_output_start_haptic(bus.as_ptr(), bus.len() as i32, device, low, 0.5, 5.0, 50.0, 256, 0) }
    };
    let stop = || {
        let mut stopped = 2;
        // SAFETY: `bus` is a live slice of `bus.len()` readable bytes.
        let status =
            unsafe { acacia_audio_output_stop_haptic(bus.as_ptr(), bus.len() as i32, Out::from(&mut stopped)) };
        (status, stopped)
    };
    enter_world(&mut app.world, |scope| {
        assert_eq!(stop(), (StatusCode::Ok, 0));
        assert_eq!(start(3, f32::NAN), StatusCode::InvalidArgument);
        assert_eq!(start(3, 1.0), StatusCode::Ok);
        assert_eq!(start(4, 1.0), StatusCode::InvalidArgument);
        let (device, _, low, high) =
            scope.with_mut(|world| AudioState::of(&world.resource::<Audio>()).haptic_bus("Music").unwrap());
        assert_eq!((device, low, high), (3, 1.0, 0.5));
        assert_eq!(stop(), (StatusCode::Ok, 1));
        assert_eq!(stop(), (StatusCode::Ok, 0));
    })
    .expect("no world is bound");
}

#[test]
fn audio_objects_cross_the_c_abi() {
    let mut app = app();
    let bus = b"Music";
    let set = |max_objects: u32, fallback: &[u8]| {
        // SAFETY: `bus` and `fallback` are live slices of their lengths.
        unsafe {
            acacia_audio_output_set_objects(
                bus.as_ptr(),
                bus.len() as i32,
                max_objects,
                fallback.as_ptr(),
                fallback.len() as i32,
            )
        }
    };
    enter_world(&mut app.world, |scope| {
        assert_eq!(set(4, b"absent"), StatusCode::InvalidArgument);
        assert_eq!(set(0, b"panning"), StatusCode::InvalidArgument);
        assert_eq!(set(4, b"panning"), StatusCode::Ok);
        let max_objects = scope.with_mut(|world| {
            AudioState::of(&world.resource::<Audio>())
                .audio_object_config()
                .unwrap()
                .max_objects
        });
        assert_eq!(max_objects, 4);
        let (mut objects, mut folded) = (9, 9);
        assert_eq!(
            acacia_audio_output_object_counts(Out::from(&mut objects), Out::from(&mut folded)),
            StatusCode::Ok
        );
        assert_eq!((objects, folded), (0, 0));
        assert_eq!(
            acacia_audio_output_object_counts(Out::null(), Out::from(&mut folded)),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_audio_output_clear_objects(), StatusCode::Ok);
        let cleared = scope.with_mut(|world| {
            AudioState::of(&world.resource::<Audio>())
                .audio_object_config()
                .is_none()
        });
        assert!(cleared);
    })
    .expect("no world is bound");
}

#[test]
fn soundfield_matrices_cross_the_c_abi() {
    let mut encoded = vec![0.0; 16];
    // SAFETY: `encoded` holds the 16 writable floats claimed.
    let status = unsafe { acacia_audio_output_soundfield_encoding_matrix(3, 1.0, 0.0, 0.0, encoded.as_mut_ptr(), 16) };
    assert_eq!(status, StatusCode::Ok);
    let expected = AmbisonicOrder::new(3)
        .unwrap()
        .encoding_matrix(Vector3::UNIT_X)
        .unwrap();
    assert_eq!(encoded, expected.gains());

    let stereo = acacia_audio_core::AudioSpeakerLayout::stereo();
    let layout = IntoFfi::into_ffi(&stereo);
    let mut decoded = vec![0.0; 32];
    let mut decode = |count: u32| {
        // SAFETY: `decoded` holds 32 writable floats, at least `count`.
        unsafe {
            acacia_audio_output_soundfield_decoding_matrix(
                3,
                Some(&layout),
                0.0,
                0.0,
                0.0,
                1.0,
                decoded.as_mut_ptr(),
                count,
            )
        }
    };
    assert_eq!(decode(32), StatusCode::Ok);
    assert_ne!(decode(31), StatusCode::Ok);
    let expected = AmbisonicOrder::new(3).unwrap().decoding_matrix(&stereo).unwrap();
    assert_eq!(decoded, expected.gains());

    // SAFETY: `encoded` holds the 16 writable floats claimed.
    let refused = unsafe { acacia_audio_output_soundfield_encoding_matrix(6, 1.0, 0.0, 0.0, encoded.as_mut_ptr(), 16) };
    assert_ne!(refused, StatusCode::Ok);
}
