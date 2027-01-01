use super::*;
use acacia_audio_device::{Audio, AudioState};
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_audio_spatial::schema::AudioReflectSettings;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use std::f32::consts::{FRAC_PI_2, PI};

#[test]
fn the_settings_cross_the_abi_and_bad_ones_stay_out() {
    let (sender, _receiver) = crossbeam_channel::bounded(8);
    let mut world = acacia_ecs::world::World::new();
    world.insert_resource(AudioState::new(sender, &AudioMixerSettings::default()).into_audio());
    let (status, settings, refused) = enter_world(&mut world, |scope| {
        let status = acacia_audio_reflect_set_settings(1, 3, 40, 80.0, -6.0);
        let settings = scope.with_mut(|world| *AudioState::of(&world.resource::<Audio>()).reflection_settings());
        let refused = acacia_audio_reflect_set_settings(1, 9, 40, 80.0, -6.0);
        (status, settings, refused)
    })
    .expect("no world is bound");
    let kept = *AudioState::of(&world.resource::<Audio>()).reflection_settings();
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(
        settings,
        AudioReflectSettings {
            enabled: true,
            max_order: 3,
            max_reflections: 40,
            max_distance: 80.0,
            level_db: -6.0,
        }
    );
    assert_ne!(refused, StatusCode::Ok);
    assert_eq!(kept, settings);
}

/// `acacia_audio_reflect_get_diffraction` into `points`: what it returned, the
/// portal limit and the shape.
fn diffraction(points: &mut [f32]) -> (i32, u8, u8) {
    let (mut max_portals, mut shape) = (u8::MAX, u8::MAX);
    // SAFETY: `points` is writable for its whole length.
    let count = unsafe {
        acacia_audio_reflect_get_diffraction(
            Out::from(&mut max_portals),
            Out::from(&mut shape),
            points.as_mut_ptr(),
            points.len() as i32,
        )
    };
    (count, max_portals, shape)
}

fn set_diffraction(max_portals: u8, shape: u8, points: &[f32]) -> StatusCode {
    // SAFETY: `points` is readable for its whole length.
    unsafe { acacia_audio_reflect_set_diffraction(max_portals, shape, points.as_ptr(), points.len() as u32) }
}

fn audio_world() -> acacia_ecs::world::World {
    let (sender, _receiver) = crossbeam_channel::bounded(8);
    let mut world = acacia_ecs::world::World::new();
    world.insert_resource(AudioState::new(sender, &AudioMixerSettings::default()).into_audio());
    world
}

#[test]
fn the_reflection_settings_read_back_what_was_set() {
    enter_world(&mut audio_world(), |_| {
        assert_eq!(acacia_audio_reflect_set_settings(1, 3, 40, 80.0, -6.0), StatusCode::Ok);
        let (mut enabled, mut order, mut count, mut distance, mut level) = (0, 0, 0, 0.0, 0.0);
        let status = acacia_audio_reflect_get_settings(
            Out::from(&mut enabled),
            Out::from(&mut order),
            Out::from(&mut count),
            Out::from(&mut distance),
            Out::from(&mut level),
        );
        assert_eq!(status, StatusCode::Ok);
        assert_eq!((enabled, order, count, distance, level), (1, 3, 40, 80.0, -6.0));

        enabled = 7;
        let refused = acacia_audio_reflect_get_settings(
            Out::from(&mut enabled),
            Out::from(&mut order),
            Out::from(&mut count),
            Out::from(&mut distance),
            Out::null(),
        );
        assert_eq!((refused, enabled), (StatusCode::InvalidArgument, 7));
        assert_eq!(
            acacia_scripting_core::error_buffer::peek_last_error(),
            "level_db: null pointer"
        );
    })
    .expect("no world is bound");
}

#[test]
fn the_diffraction_settings_cross_the_abi_and_bad_ones_stay_out() {
    enter_world(&mut audio_world(), |_| {
        for (shape, _) in SHAPES.iter().enumerate() {
            let points = [0.0, 0.1, FRAC_PI_2, 0.6, PI, 1.0];
            assert_eq!(set_diffraction(2, shape as u8, &points), StatusCode::Ok);
            let mut read = [0.0; 6];
            assert_eq!(diffraction(&mut read), (6, 2, shape as u8));
            assert_eq!(read, points);
        }
        let mut short = [9.0; 4];
        assert_eq!(diffraction(&mut short).0, 6);
        assert_eq!(short, [9.0; 4]);

        assert_ne!(set_diffraction(2, 5, &[0.0, 0.0, PI, 1.0]), StatusCode::Ok);
        assert_ne!(set_diffraction(2, 0, &[0.0, 0.0, PI]), StatusCode::Ok);
        assert_ne!(set_diffraction(2, 0, &[90.0, 0.0, 10.0, 1.0]), StatusCode::Ok);
        assert_eq!(diffraction(&mut []), (6, 2, 4));
    })
    .expect("no world is bound");
    assert_eq!(diffraction(&mut []).0, -1);
}
