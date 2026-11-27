use super::*;
use acacia_audio_io::AudioInput;
use acacia_audio_io::AudioInputSession;
use acacia_audio_pcm::AudioTimestampSource;
use acacia_audio_pcm::CaptureTimestamp;

fn host(nanos: u64, delay: u64) -> CaptureTimestamp {
    CaptureTimestamp {
        host_time_nanos: nanos,
        callback_delay_nanos: delay,
        source: AudioTimestampSource::Host,
    }
}

#[test]
fn ffi_reads_preserve_timestamps_and_gap_metadata() {
    use crate::ffi_types::FfiAudioPcmRead;
    use acacia_scripting_core::StatusCode;
    use acacia_scripting_core::abi::Out;
    use acacia_scripting_core::ffi::world_ptr::enter_world;
    let clock = clock(48_000);
    clock.advance(5000);
    let (mut writer, reader) = ring(4, 1, &clock);
    let session = AudioInputSession::with_capture(reader, format(48_000, 1, 48_000, 1)).unwrap();
    let mut input = AudioInput::new();
    let id = input.retain_managed(session);
    let mut world = acacia_ecs::world::World::new();
    world.insert_resource(input);
    let mut samples = [0.0; 4];
    let mut read = FfiAudioPcmRead {
        source_frame: 0,
        host_time_nanos: 0,
        dsp_sample: 0,
        dropped_frames: 0,
        frames: 0,
        dsp_sample_rate: 0,
        discontinuous: 0,
        timestamp_source: 0,
    };
    enter_world(&mut world, |_| {
        writer.write_at(&[1.0; 9], host(1_000_000_000, 0));
        assert_eq!(
            // SAFETY: `samples` is writable for the 4 floats passed with it.
            unsafe {
                crate::device::input::acacia_audio_input_read(
                    id.0,
                    samples.as_mut_ptr(),
                    4,
                    Out::from(&mut read),
                )
            },
            StatusCode::Ok
        );
        writer.write_at(&[0.5; 4], host(2_000_000_000, 1_000_000));
        assert_eq!(
            // SAFETY: `samples` is writable for the 4 floats passed with it.
            unsafe {
                crate::device::input::acacia_audio_input_read(
                    id.0,
                    samples.as_mut_ptr(),
                    4,
                    Out::from(&mut read),
                )
            },
            StatusCode::Ok
        );
    })
    .expect("no world is bound");
    assert_eq!(read.frames, 4);
    assert_eq!(read.source_frame, 9);
    assert_eq!(read.host_time_nanos, 2_000_000_000);
    assert_eq!(read.dsp_sample, 4952);
    assert_eq!(read.dsp_sample_rate, 48_000);
    assert_eq!(read.dropped_frames, 5);
    assert_eq!(read.discontinuous, 1);
    assert_eq!(read.timestamp_source, 1);
    assert_eq!(samples, [0.5; 4]);
}
