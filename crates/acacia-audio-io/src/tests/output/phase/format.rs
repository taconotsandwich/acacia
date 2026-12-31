use super::*;
use acacia_audio_core::ChannelMixMatrixInternal;

#[test]
fn native_tags_preserve_the_selected_format_and_speaker_count() {
    for (tag, layout) in layouts() {
        let format = audio_format(44_100, &layout).unwrap();
        // SAFETY: plain property reads on a live, fully initialized format.
        unsafe {
            assert!(format.isStandard());
            assert_eq!(format.sampleRate(), 44_100.0);
            assert_eq!(format.channelCount() as usize, layout.channels());
            assert_eq!(format.channelLayout().unwrap().layoutTag(), tag);
        }
    }
    assert!(output_layout(&AudioSpeakerLayout::discrete(6).unwrap()).is_err());
}

#[test]
fn channel_identity_survives_expansion_and_atmos_reordering() {
    for source in [
        AudioSpeakerLayout::new(vec![
            AudioSpeaker::SideRight,
            AudioSpeaker::FrontLeft,
            AudioSpeaker::LowFrequency,
        ])
        .unwrap(),
        AudioSpeakerLayout::surround_7_1_4(),
    ] {
        let destination = output_layout(&source).unwrap();
        let matrix = acacia_audio_core::AudioChannelMixMatrix::for_layouts(&source, &destination);
        for (index, speaker) in source.speakers().unwrap().iter().enumerate() {
            let mut input = vec![0.0; source.channels()];
            input[index] = 1.0;
            let mut output = vec![0.0; destination.channels()];
            matrix.process_frame(&input, &mut output);
            for (channel, actual) in output.iter().enumerate() {
                assert_eq!(
                    *actual,
                    if destination.speakers().unwrap()[channel] == *speaker {
                        1.0
                    } else {
                        0.0
                    }
                );
            }
        }
    }
}
