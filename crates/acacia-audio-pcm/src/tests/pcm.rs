use super::*;

fn pair(capacity: u32) -> (Tap, AudioPcmSubscription) {
    let clock = Arc::new(DspClock::new(1000));
    subscribe(
        AudioPcmFormat {
            sample_rate: 1000,
            channels: 2,
        },
        clock,
        AudioPcmOptions {
            capacity_frames: capacity,
        },
        None,
    )
    .unwrap()
}

#[test]
fn partial_reads_preserve_pcm_and_exact_dsp_time() {
    let (mut tap, mut reader) = pair(8);
    tap.analyze(&[1.0, -1.0, 2.0, -2.0, 3.0, -3.0], 2, 1000, 500);
    let mut output = [0.0; 4];
    let first = reader.read(&mut output).unwrap();
    assert_eq!(output, [1.0, -1.0, 2.0, -2.0]);
    assert_eq!((first.frames, first.source_frame, first.dsp_sample), (2, 0, 500));
    assert_eq!(first.host_time_nanos, 500_000_000);
    assert_eq!(first.timestamp_source, AudioTimestampSource::Dsp);
    assert_eq!(reader.status().available_frames, 1);
    let second = reader.read(&mut output).unwrap();
    assert_eq!((second.frames, second.source_frame, second.dsp_sample), (1, 2, 502));
    assert_eq!(second.host_time_nanos, 502_000_000);
    assert_eq!(output[..2], [3.0, -3.0]);
    assert!(!second.discontinuous);
}

#[test]
fn overflow_and_clock_discontinuities_are_reported_once() {
    let (mut tap, mut reader) = pair(2);
    tap.analyze(&[1.0; 8], 2, 1000, 100);
    assert_eq!(reader.status().dropped_frames, 2);
    assert_eq!(reader.read(&mut [0.0; 8]).unwrap().frames, 2);
    tap.analyze(&[2.0; 4], 2, 1000, 104);
    let gap = reader.read(&mut [0.0; 2]).unwrap();
    assert_eq!((gap.source_frame, gap.dsp_sample, gap.dropped_frames), (4, 104, 2));
    assert!(gap.discontinuous);
    let rest = reader.read(&mut [0.0; 2]).unwrap();
    assert!(!rest.discontinuous);
    assert_eq!(rest.dropped_frames, 0);
    tap.analyze(&[3.0; 4], 2, 1000, 1000);
    let jump = reader.read(&mut [0.0; 4]).unwrap();
    assert!(jump.discontinuous);
    assert_eq!(jump.dropped_frames, 0);
    tap.reset();
    tap.analyze(&[4.0; 4], 2, 1000, 1002);
    assert!(reader.read(&mut [0.0; 2]).unwrap().discontinuous);
    assert!(!reader.read(&mut [0.0; 2]).unwrap().discontinuous);
}

#[test]
fn invalid_reads_leave_pcm_queued_and_stopped_readers_can_drain() {
    let (mut tap, mut reader) = pair(8);
    tap.analyze(&[0.5; 8], 2, 1000, 0);
    assert!(reader.read(&mut [0.0; 3]).is_err());
    assert_eq!(reader.read(&mut []).unwrap().frames, 0);
    assert_eq!(reader.status().available_frames, 4);
    reader.stop();
    tap.analyze(&[1.0; 8], 2, 1000, 4);
    assert!(reader.status().finished);
    let mut out = [0.0; 8];
    assert_eq!(reader.read(&mut out).unwrap().frames, 4);
    assert_eq!(out, [0.5; 8]);
    assert_eq!(reader.read(&mut out).unwrap().frames, 0);
}

#[test]
fn format_change_or_source_destruction_finishes_without_reinterpreting_queued_frames() {
    for rate in [1000, 2000] {
        let (mut tap, mut reader) = pair(8);
        tap.analyze(&[0.25; 8], 2, 1000, 0);
        if rate == 1000 {
            drop(tap);
        } else {
            tap.analyze(&[1.0; 8], 2, rate, 4);
        }
        assert!(reader.status().finished);
        assert_eq!(
            reader.format(),
            AudioPcmFormat {
                sample_rate: 1000,
                channels: 2
            }
        );
        assert_eq!(reader.read(&mut [0.0; 8]).unwrap().frames, 4);
        assert_eq!(reader.read(&mut [0.0; 8]).unwrap().frames, 0);
    }
}

#[test]
fn reader_capacity_is_bounded_to_a_mebiframe() {
    let format = AudioPcmFormat {
        sample_rate: 1000,
        channels: 2,
    };
    for (capacity_frames, valid) in [(0, false), (1, true), (1_048_576, true), (1_048_577, false)] {
        let options = AudioPcmOptions { capacity_frames };
        assert_eq!(options.validate_at(format).is_ok(), valid, "{capacity_frames} frames");
    }
}

#[test]
fn a_tap_reports_its_analyzer_name() {
    let (tap, _reader) = pair(8);
    assert_eq!(tap.name(), "PCM subscription");
}
