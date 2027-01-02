use acacia_audio::{Audio, AudioClip, AudioError, AudioPlayOptions, engine::AudioState};
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_ffi::acacia_audio_set_default_spatializer;
use acacia_scripting_core::{StatusCode, ffi::world_ptr::enter_world};
use std::{
    ptr,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

#[test]
fn default_selection_controls_subsequent_plays_and_can_be_cleared() {
    let (mut world, rx) = super::support::voice_world();
    let calls = Arc::new(AtomicUsize::new(0));
    let observed = Arc::clone(&calls);
    AudioState::of_mut(&mut world.resource_mut::<Audio>())
        .register_spatializer("custom-耳", move |_| {
            observed.fetch_add(1, Ordering::Relaxed);
            Err(AudioError::InvalidClipMetadata)
        })
        .unwrap();
    let clip = AudioClip::buffered(Arc::from([0.25; 480]), 48_000, 1, 480, 0.01);
    let play = |world: &mut acacia_ecs::World| {
        AudioState::of_mut(&mut world.resource_mut::<Audio>()).play(&clip, &AudioPlayOptions::default())
    };
    enter_world(&mut world, |scope| {
        let name = "custom-耳";
        assert_eq!(
            // SAFETY: the name points at its own UTF-8 bytes.
            unsafe { acacia_audio_set_default_spatializer(name.as_ptr(), name.len() as i32) },
            StatusCode::Ok
        );
        assert!(scope.with_mut(play).is_err());
        assert_eq!(calls.load(Ordering::Relaxed), 1);
        assert!(rx.is_empty());

        let missing = b"missing";
        assert_eq!(
            // SAFETY: the name points at its own bytes.
            unsafe { acacia_audio_set_default_spatializer(missing.as_ptr(), missing.len() as i32) },
            StatusCode::InvalidArgument
        );
        assert!(scope.with_mut(play).is_err());
        assert_eq!(calls.load(Ordering::Relaxed), 2);
        assert_eq!(
            // SAFETY: a null name with length 0 reads nothing.
            unsafe { acacia_audio_set_default_spatializer(ptr::null(), 0) },
            StatusCode::Ok
        );
        assert!(scope.with_mut(play).is_ok());
        assert_eq!(calls.load(Ordering::Relaxed), 2);
    })
    .expect("no world is bound");
}

#[test]
fn default_selection_rejects_bad_utf8_and_pointer_lengths() {
    let (mut world, _) = super::support::voice_world();
    enter_world(&mut world, |_| {
        assert_eq!(
            // SAFETY: the export refuses a null name with nonzero length before reading it.
            unsafe { acacia_audio_set_default_spatializer(ptr::null(), 1) },
            StatusCode::InvalidArgument
        );
        assert_eq!(
            // SAFETY: the export refuses the negative length before reading anything.
            unsafe { acacia_audio_set_default_spatializer(ptr::null(), -1) },
            StatusCode::InvalidArgument
        );
        assert_eq!(
            // SAFETY: the name points at its own single byte.
            unsafe { acacia_audio_set_default_spatializer([255].as_ptr(), 1) },
            StatusCode::InvalidArgument
        );
    })
    .expect("no world is bound");
    assert_eq!(
        // SAFETY: a null name with length 0 reads nothing.
        unsafe { acacia_audio_set_default_spatializer(ptr::null(), 0) },
        StatusCode::InternalError
    );
}
