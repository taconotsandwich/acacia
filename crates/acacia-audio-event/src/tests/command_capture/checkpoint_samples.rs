use super::*;
use acacia_audio_core::AudioMemoryCategory;
use acacia_audio_core::clip::AudioClip;
use acacia_audio_mixer::command_capture::AudioCheckpointStatus;
use acacia_audio_mixer::command_capture::AudioCommandCaptureOptions;
use acacia_audio_mixer::state::options::PlayOptions;
use acacia_audio_mixer::voice::granular::GranularOptions;

fn source() -> (AudioClip, std::sync::Weak<[f32]>) {
    let data: std::sync::Arc<[f32]> = (0..48000 * 2)
        .map(|index| (index as f32 * 0.037).sin() * 0.37)
        .collect();
    let weak = std::sync::Arc::downgrade(&data);
    (AudioClip::buffered(data, 48000, 2, 48000, 1.0), weak)
}

#[test]
fn command_capture_checkpoint_retains_pcm_after_voice_and_asset_release() {
    for granular in [false, true] {
        let mut run = Run::new();
        let memory = run.audio.memory();
        let baseline = memory
            .usage(Some(AudioMemoryCategory::Recording))
            .reserved_bytes;
        let (clip, weak) = source();
        let voice = if granular {
            run.audio
                .play_granular(&clip, GranularOptions::default(), &PlayOptions::default())
                .unwrap()
        } else {
            run.audio
                .play(
                    &clip,
                    &PlayOptions {
                        looping: true,
                        ..Default::default()
                    },
                )
                .unwrap()
        };
        run.render(193);
        let capture = run
            .audio
            .capture_commands(AudioCommandCaptureOptions {
                max_checkpoint_bytes: 512 * 1024,
                ..Default::default()
            })
            .unwrap();
        run.samples.clear();
        run.render(31);
        run.audio.stop(voice, Fade::NONE).unwrap();
        run.render(19);
        capture.stop();
        let expected = std::mem::take(&mut run.samples);
        drop(clip);
        drop(run);
        assert!(weak.upgrade().is_some());
        let retained = memory
            .usage(Some(AudioMemoryCategory::Recording))
            .reserved_bytes;
        memory
            .set_limit(Some(AudioMemoryCategory::Recording), retained)
            .unwrap();
        let log = capture.snapshot();
        assert_eq!(log.status.checkpoint, AudioCheckpointStatus::Ready);
        assert!(log.status.checkpoint_bytes < 512 * 1024);
        let first = serde_json::to_vec(&log).unwrap();
        assert_eq!(first, serde_json::to_vec(&capture.snapshot()).unwrap());
        std::thread::scope(|scope| {
            let captured = &capture;
            let first = &first;
            for _ in 0..3 {
                scope.spawn(move || {
                    assert_eq!(*first, serde_json::to_vec(&captured.snapshot()).unwrap())
                });
            }
        });
        assert_eq!(
            memory
                .usage(Some(AudioMemoryCategory::Recording))
                .reserved_bytes,
            retained,
            "repeated snapshots use the checkpoint's pre-admitted saved metadata"
        );
        drop(capture);
        assert_eq!(
            memory
                .usage(Some(AudioMemoryCategory::Recording))
                .reserved_bytes,
            baseline
        );
        assert!(weak.upgrade().is_none());
        assert_eq!(replay(log, &[1, 17, 113]), expected);
    }
}

#[test]
fn command_capture_checkpoint_charges_all_pcm_against_its_capacity_before_render_copying() {
    let mut run = Run::new();
    let (clip, _) = source();
    for _ in 0..4 {
        run.audio
            .play(
                &clip,
                &PlayOptions {
                    looping: true,
                    ..Default::default()
                },
            )
            .unwrap();
    }
    run.render(113);
    let capture = run
        .audio
        .capture_commands(AudioCommandCaptureOptions {
            max_checkpoint_bytes: 1024 * 1024,
            ..Default::default()
        })
        .unwrap();
    run.render(37);
    capture.stop();
    let status = capture.snapshot().status;
    assert_eq!(status.checkpoint, AudioCheckpointStatus::CapacityExceeded);
    assert_eq!(status.checkpoint_bytes, 1024 * 1024);
    drop(capture);
    let capture = run
        .audio
        .capture_commands(AudioCommandCaptureOptions {
            max_checkpoint_bytes: 2 * 1024 * 1024,
            ..Default::default()
        })
        .unwrap();
    run.samples.clear();
    run.render(73);
    let log = checkpoint::finish(run, capture);
    assert!(log.status.checkpoint_bytes >= 48000 * 2 * 4 * 4);
    assert!(log.status.checkpoint_bytes < 2 * 1024 * 1024);
}
