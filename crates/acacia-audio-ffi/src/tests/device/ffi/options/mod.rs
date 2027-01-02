use super::*;
#[cfg(test)]
use acacia_audio_clock::AudioFade;

/// Resolves options that set no spatializer name.
fn resolve(options: &FfiAudioPlayOptions) -> Result<ResolvedPlayOptions, acacia_audio_core::AudioError> {
    assert_eq!(options.flags & PLAY_OPT_SPATIALIZER, 0);
    resolve_play_options(
        Some(options),
        &[],
        None,
        &[],
        Default::default(),
        None,
        None,
        &[],
        None,
        false,
        &acacia_audio_core::AudioMemory::default(),
    )
}

#[test]
fn source_listener_defaults_can_be_overridden_with_an_explicit_empty_mask() {
    let defaults = AudioSourceSettings {
        listeners: acacia_audio_spatial::spatial::listeners::AudioListenerSelection::default()
            .with_mask(128)
            .with_blend(acacia_audio_spatial::spatial::listeners::AudioListenerBlend::Weighted),
        ..Default::default()
    };
    let resolve_over_defaults = |options: Option<&FfiAudioPlayOptions>| {
        resolve_play_options(
            options,
            &[],
            None,
            &[],
            Default::default(),
            None,
            None,
            &[],
            Some((&defaults).into()),
            true,
            &acacia_audio_core::AudioMemory::default(),
        )
    };
    assert_eq!(resolve_over_defaults(None).unwrap().listeners, defaults.listeners);
    let mut options = FfiAudioPlayOptions::default();
    assert_eq!(
        resolve_over_defaults(Some(&options)).unwrap().listeners,
        defaults.listeners
    );
    options.flags = PLAY_OPT_LISTENERS;
    assert_eq!(
        resolve_over_defaults(Some(&options)).unwrap().listeners,
        acacia_audio_spatial::spatial::listeners::AudioListenerSelection::default()
            .with_mask(0)
            .with_blend(acacia_audio_spatial::spatial::listeners::AudioListenerBlend::Nearest)
    );
    options.listener_blend = 2;
    assert!(resolve_over_defaults(Some(&options)).is_err());
}

#[test]
fn playback_options_end_with_time_stretch_in_the_c_layout() {
    assert_eq!(std::mem::size_of::<FfiAudioPlayOptions>(), 136);
    assert_eq!(std::mem::offset_of!(FfiAudioPlayOptions, loop_start), 80);
    assert_eq!(std::mem::offset_of!(FfiAudioPlayOptions, tempo), 96);
}

#[test]
fn markers_are_copied_and_loop_and_cue_options_are_validated() {
    let mut positions = [0.25, 0.5];
    let mut ffi = FfiAudioPlayOptions {
        flags: PLAY_OPT_IGNORE_CLIP_MARKERS | PLAY_OPT_LOOP_REGION,
        loop_start: 1 << 32,
        loop_end: (1 << 32) + 10,
        ..Default::default()
    };
    let resolve_with = |ffi: &FfiAudioPlayOptions, markers: &[f32]| {
        resolve_play_options(
            Some(ffi),
            &[],
            None,
            markers,
            Default::default(),
            None,
            None,
            &[],
            None,
            false,
            &acacia_audio_core::AudioMemory::default(),
        )
    };
    let resolved = resolve_with(&ffi, &positions).unwrap();
    positions.fill(f32::NAN);
    assert_eq!(resolved.marker_positions, [0.25, 0.5]);
    assert!(!resolved.use_clip_markers);
    assert_eq!(resolved.loop_region, Some(ffi.loop_start..ffi.loop_end));
    assert!(resolve_with(&ffi, &positions).is_err());
    let many = [0.0; 4097];
    // SAFETY: `many` holds 4097 readable floats.
    assert!(unsafe { marker_positions(many.as_ptr(), 4097) }.is_err());
    // SAFETY: a null pointer is rejected before it is read.
    assert!(unsafe { marker_positions(std::ptr::null(), 2) }.is_err());
    // SAFETY: a zero count reads nothing.
    let empty = unsafe { marker_positions(std::ptr::null(), 0) };
    assert!(empty.is_ok_and(|markers| markers.is_empty()));
    ffi.loop_end = ffi.loop_start;
    assert!(resolve(&ffi).is_err());
    ffi.flags = 0;
    let resolved = resolve(&ffi).unwrap();
    assert!(resolved.use_clip_markers);
    assert!(resolved.loop_region.is_none());
}

#[test]
fn authored_fade_shape_crosses_play_options_and_invalid_values_fail() {
    let mut options = FfiAudioPlayOptions {
        flags: PLAY_OPT_FADE_IN,
        fade_in_shape: 3,
        fade_in_seconds: 0.25,
        ..Default::default()
    };
    assert_eq!(resolve(&options).unwrap().fade_in, AudioFade::s_curve(0.25));
    options.fade_in_shape = 255;
    assert!(resolve(&options).is_err());
    options.fade_in_shape = 0;
    options.fade_in_seconds = f32::NAN;
    assert!(resolve(&options).is_err());

    // Without the flag the fade fields are neither read nor checked.
    let unset = AudioPlayOptions::default().fade_in;
    options.flags = 0;
    assert_eq!(resolve(&options).unwrap().fade_in, unset);
    options.fade_in_shape = 3;
    options.fade_in_seconds = 0.25;
    assert_eq!(resolve(&options).unwrap().fade_in, unset);
}
