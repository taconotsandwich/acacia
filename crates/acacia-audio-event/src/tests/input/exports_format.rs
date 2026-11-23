use super::*;

#[test]
fn effective_device_format_and_stable_capture_format_cross_the_abi_separately() {
    let (mut world, writer, session) = capturing_world(2);
    writer
        .shared()
        .set_device_format(acacia_audio_mixer::input::DeviceFormat {
            buffering: acacia_audio_mixer::buffering::AudioStreamBuffering {
                callback_frames: Some(120),
                maximum_frames: Some(960),
                fragment_frames: Some(120),
                device_latency_nanos: Some(0),
                ..Default::default()
            },
            id: "new:mic".into(),
            name: "Replacement microphone".into(),
            sample_rate: 24_000,
            channels: 1,
        });
    enter_world(&mut world, |_| {
        let mut format = idle_format();
        assert_eq!(
            acacia_audio_input_get_format(session, Out::from(&mut format)),
            1
        );
        assert_eq!(
            (format.device_sample_rate, format.device_channels),
            (24_000, 1)
        );
        assert_eq!(
            (format.capture_sample_rate, format.capture_channels),
            (RATE, 2)
        );
        assert_eq!((format.sample_rate, format.channels), (RATE, 2));
        assert_eq!(format.buffering.present, 396);
        assert_eq!(format.buffering.callback_frames, 120);
        assert_eq!(format.buffering.maximum_frames, 960);
        assert_eq!(format.buffering.fragment_frames, 120);
        assert_eq!(format.buffering.device_latency_nanos, 0);
        assert_eq!(text(session, acacia_audio_input_get_device_id), "new:mic");
        assert_eq!(
            text(session, acacia_audio_input_get_device_name),
            "Replacement microphone"
        );
    })
    .expect("no world is bound");
}

#[test]
fn wide_input_format_samples_and_frame_positions_cross_the_abi() {
    for channels in [12, 64] {
        let (mut world, mut writer, session) = capturing_world(channels);
        let samples: Vec<_> = (0..3 * usize::from(channels))
            .map(|index| index as f32 / 256.0)
            .collect();
        writer.write(&samples);
        enter_world(&mut world, |_| {
            let mut format = idle_format();
            assert_eq!(
                acacia_audio_input_get_format(session, Out::from(&mut format)),
                1
            );
            assert_eq!(
                (format.capture_channels, format.channels),
                (channels, channels)
            );
            let mut output = vec![0.0; 2 * usize::from(channels)];
            for frames in [2, 1] {
                let (status, read) = read_into(session, &mut output);
                assert_eq!(status, StatusCode::Ok);
                assert_eq!(read.frames, frames);
                let start = if frames == 2 {
                    0
                } else {
                    2 * usize::from(channels)
                };
                assert_eq!(
                    &output[..frames as usize * usize::from(channels)],
                    &samples[start..start + frames as usize * usize::from(channels)]
                );
            }
            let mut position = FfiAudioInputPosition {
                captured: 0,
                consumed: 0,
                dsp_sample: 0,
            };
            assert_eq!(
                acacia_audio_input_get_position(session, Out::from(&mut position)),
                StatusCode::Ok
            );
            assert_eq!((position.captured, position.consumed), (3, 3));
        })
        .expect("no world is bound");
    }
}
