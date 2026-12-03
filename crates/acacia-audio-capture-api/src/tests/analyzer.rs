use super::*;

#[test]
fn every_analyzer_event_survives_its_capture_header() {
    let events = [
        RecordedAnalyzerEvent::Block(RecordedAnalyzerBlock {
            samples: 256,
            channels: 2,
            sample_rate: 48_000,
            dsp_sample: 1 << 40,
            reset: true,
        }),
        RecordedAnalyzerEvent::Block(RecordedAnalyzerBlock {
            samples: 1,
            channels: 7,
            sample_rate: 44_100,
            dsp_sample: 3,
            reset: false,
        }),
        RecordedAnalyzerEvent::ClipWrite(RecordedClipWrite {
            frames: 128,
            accepted: 96,
            paused: true,
            limit_reached: false,
        }),
        RecordedAnalyzerEvent::ClipWrite(RecordedClipWrite {
            frames: 7,
            accepted: 5,
            paused: false,
            limit_reached: true,
        }),
        RecordedAnalyzerEvent::FileWrite(RecordedFileWrite {
            frames: 512,
            accepted: 500,
            paused: true,
            stopped: false,
            finished: true,
        }),
        RecordedAnalyzerEvent::FileWrite(RecordedFileWrite {
            frames: 9,
            accepted: 2,
            paused: false,
            stopped: true,
            finished: false,
        }),
        RecordedAnalyzerEvent::PcmState {
            closed: true,
            finished: false,
        },
        RecordedAnalyzerEvent::PcmState {
            closed: false,
            finished: true,
        },
        RecordedAnalyzerEvent::PcmWrite {
            frames: 64,
            accepted: 33,
        },
        RecordedAnalyzerEvent::Onset {
            dsp_sample: u64::MAX - 5,
            strength_bits: 0.75f32.to_bits(),
            sample_rate: 96_000,
            accepted: true,
        },
        RecordedAnalyzerEvent::Onset {
            dsp_sample: 12,
            strength_bits: 1,
            sample_rate: 8_000,
            accepted: false,
        },
    ];
    for event in events {
        assert_eq!(RecordedAnalyzerEvent::from_header(event.header()), event);
    }
}
