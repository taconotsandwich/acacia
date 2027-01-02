use super::*;
use acacia_audio_core::engine::RawId as _;

fn limits() -> ReflectionLimits {
    ReflectionLimits {
        slots: 1,
        entries: 2,
        delay_frames: 7,
        taps: 2,
        max_frames: 4,
    }
}

fn tap(id: u32, delay_frames: u32) -> VoiceTap {
    VoiceTap {
        id,
        delay_frames,
        path: VoicePath {
            gain: 1.0,
            ..Default::default()
        },
        ..Default::default()
    }
}

#[test]
fn a_delay_reads_whole_samples_exactly_and_between_them_linearly() {
    let samples = [1.0, 2.0, 4.0, 8.0];
    assert_eq!(read_delayed(&samples, 2, 0.0), 4.0);
    assert_eq!(read_delayed(&samples, 2, 1.0), 2.0);
    assert_eq!(read_delayed(&samples, 2, 2.0), 1.0);
    assert_eq!(read_delayed(&samples, 2, 3.0), 8.0);
    assert_eq!(read_delayed(&samples, 0, 1.0), 8.0);
    assert_eq!(read_delayed(&samples, 2, 0.5), 3.0);
    assert_eq!(read_delayed(&samples, 0, 0.5), 4.5);
}

#[test]
fn limits_refuse_nothing_to_hold_and_more_than_a_buffer_can_address() {
    assert!(limits().validate().is_ok());
    for broken in [
        ReflectionLimits { slots: 0, ..limits() },
        ReflectionLimits {
            max_frames: 0,
            ..limits()
        },
        ReflectionLimits {
            delay_frames: u32::MAX,
            ..limits()
        },
    ] {
        assert!(broken.validate().is_err());
    }
    let wider = ReflectionLimits { taps: 9, ..limits() };
    assert!(wider.covers(&limits()));
    assert!(!limits().covers(&wider));
    assert_eq!(limits().union(&wider), wider);
}

#[test]
fn larger_storage_keeps_the_newest_samples_behind_its_write_point() {
    let memory = AudioMemory::default();
    let mut small = ReflectionStorage::new(limits(), &memory).unwrap();
    let line = &mut small.lines[0];
    line.voice = Some(AudioVoiceId::from_raw(9));
    line.written = true;
    line.load(&[tap(1, 3)], 7);
    let frames = line.samples.len();
    for (index, sample) in line.samples.iter_mut().enumerate() {
        *sample = index as f32;
    }
    line.write = 5;

    let mut large = ReflectionStorage::new(
        ReflectionLimits {
            delay_frames: 40,
            ..limits()
        },
        &memory,
    )
    .unwrap();
    assert!(large.covers(&small));
    large.take_over(&mut small);
    let line = &large.lines[0];
    assert_eq!(line.voice, Some(AudioVoiceId::from_raw(9)));
    assert_eq!(line.taps.len(), 1);
    assert_eq!(line.write, 0);
    let last = line.samples.len() - 1;
    for back in 0..frames {
        let expected = (5 + frames - 1 - back) % frames;
        assert_eq!(line.samples[last - back], expected as f32);
    }
}

#[test]
fn a_full_table_gives_up_only_a_voice_that_has_gone() {
    let memory = AudioMemory::default();
    let mut storage = ReflectionStorage::new(limits(), &memory).unwrap();
    let taps = || vec![tap(1, 0)].into_boxed_slice();
    for voice in [AudioVoiceId::from_raw(1), AudioVoiceId::from_raw(2)] {
        assert_eq!(storage.set_voice_taps(voice, taps(), true, None), (None, None));
    }
    assert!(storage.is_full());

    let (retired, refused) = storage.set_voice_taps(AudioVoiceId::from_raw(3), taps(), true, None);
    assert!(retired.is_none());
    assert!(refused.is_some());

    let (retired, refused) =
        storage.set_voice_taps(AudioVoiceId::from_raw(3), taps(), true, Some(AudioVoiceId::from_raw(1)));
    assert_eq!(retired.map(|(voice, _)| voice), Some(AudioVoiceId::from_raw(1)));
    assert!(refused.is_none());
    assert!(storage.voices().any(|voice| *voice == AudioVoiceId::from_raw(3)));
    assert!(!storage.voices().any(|voice| *voice == AudioVoiceId::from_raw(1)));

    let (retired, refused) = storage.set_voice_taps(AudioVoiceId::from_raw(3), Box::default(), true, None);
    assert_eq!(retired.map(|(voice, _)| voice), Some(AudioVoiceId::from_raw(3)));
    assert!(refused.is_some());
    assert!(!storage.is_full());

    let (retired, refused) = storage.set_voice_taps(AudioVoiceId::from_raw(4), taps(), false, None);
    assert!(retired.is_none());
    assert!(refused.is_some(), "a voice the mixer does not hold stays out");
}

#[test]
fn a_tap_that_stays_keeps_its_place_and_one_that_left_fades() {
    let memory = AudioMemory::default();
    let mut storage = ReflectionStorage::new(limits(), &memory).unwrap();
    let line = &mut storage.lines[0];
    line.load(&[tap(1, 3)], 7);
    assert_eq!(line.taps[0].level, 1.0, "nothing to click on yet");
    assert_eq!(line.tail_frames(), 3);

    line.written = true;
    line.load(&[tap(1, 9), tap(2, 2)], 7);
    assert_eq!(line.taps[0].delay, 3.0);
    assert_eq!(line.taps[0].target_delay, 7.0, "clamped to what storage reads");
    assert_eq!(line.taps[1].level, 0.0, "fades in over what is sounding");
    assert_eq!(line.tail_frames(), 7);

    line.load(&[], 7);
    assert_eq!(line.tail_frames(), 0);
    assert!(line.taps.iter().all(|tap| tap.target_level == 0.0));
    assert!(line.taps[0].audible());
}

#[test]
fn the_mixer_takes_storage_that_holds_its_blocks_and_retires_storage_that_does_not() {
    let mut engine = crate::mixer::MixerEngine::new_from_config(&crate::AudioMixerSettings {
        buffer_size: 16,
        ..Default::default()
    });
    let fitting = ReflectionLimits {
        slots: engine.spatial_voices.len() as _,
        max_frames: engine.render_limits.max_frames as _,
        ..limits()
    };
    let short = ReflectionLimits {
        max_frames: fitting.max_frames - 1,
        ..fitting
    };
    let prepare = |limits| {
        crate::command::AudioCommand::Reflect(crate::command::ReflectCommand::Prepare {
            storage: Box::new(ReflectionStorage::new(limits, &AudioMemory::default()).unwrap()),
        })
    };
    engine.apply_command(prepare(short)).unwrap();
    assert!(engine.reflections.is_none());
    engine.apply_command(prepare(fitting)).unwrap();
    assert_eq!(
        engine.reflections.as_ref().map(|storage| storage.limits()),
        Some(fitting)
    );
}
