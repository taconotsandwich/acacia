use super::*;
use crate::Timeline;
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::{AudioMemory, AudioMemoryCategory};

const REPLAYED: u64 = 9;

const BLOCK: RecordedAnalyzerBlock = RecordedAnalyzerBlock {
    samples: 128,
    channels: 2,
    sample_rate: 48_000,
    dsp_sample: 256,
    reset: true,
};

const CLIP: RecordedClipWrite = RecordedClipWrite {
    frames: 64,
    accepted: 48,
    paused: false,
    limit_reached: true,
};

const FILE: RecordedFileWrite = RecordedFileWrite {
    frames: 32,
    accepted: 32,
    paused: true,
    stopped: false,
    finished: true,
};

fn onset(dsp_sample: u64, strength: f32, accepted: bool) -> RecordedAnalyzerEvent {
    RecordedAnalyzerEvent::Onset {
        dsp_sample,
        strength_bits: strength.to_bits(),
        sample_rate: 48_000,
        accepted,
    }
}

fn capture_buffer(memory: &AudioMemory) -> Arc<InputCaptureBuffer> {
    let timeline = Arc::new(Timeline::new(4, memory).unwrap());
    Arc::new(InputCaptureBuffer::new(4096, timeline, memory).unwrap())
}

fn replay(memory: &AudioMemory, events: &[RecordedAnalyzerEvent]) -> (Arc<AnalyzerReplay>, Arc<ReplayFailure>) {
    let observations: Vec<_> = events
        .iter()
        .map(|&event| RecordedAnalyzerObservation {
            analyzer: REPLAYED,
            event,
        })
        .collect();
    let failure = ReplayFailure::new(memory).unwrap();
    let replay = AnalyzerReplay::new(
        DspBuffer::copy_from(&observations, memory).unwrap(),
        Arc::clone(&failure),
        memory.reserve(AudioMemoryCategory::Recording, 0).unwrap(),
    );
    (Arc::new(replay), failure)
}

fn replaying(replay: &Arc<AnalyzerReplay>) -> AnalyzerRecording<&'static str> {
    let mut recording = AnalyzerRecording::new("analyzer");
    assert!(
        recording
            .replace_trace(Some(AnalyzerTrace::replay(REPLAYED, Arc::clone(replay))))
            .is_none()
    );
    recording
}

#[test]
fn untraced_recording_passes_native_results_through() {
    let mut recording = AnalyzerRecording::new(5_u32);
    assert_eq!(*recording.definition(), 5);
    assert!(!recording.processed());
    assert_eq!(recording.identity(), None);
    assert!(!recording.replaying());
    assert!(recording.observe(64, 2, 48_000, 0, true));
    assert!(recording.processed());
    assert!(!recording.observe(64, 2, 48_000, 64, false));
    assert_eq!(recording.pcm_state((false, true)), (false, true));
    assert_eq!(recording.pcm_state((true, false)), (true, false));
    assert_eq!(recording.pcm_write(16, 11), 11);
    assert!(recording.onset(5, 0.5, 48_000, || true));
    assert!(!recording.onset(5, 0.5, 48_000, || false));
    let mut expected = Vec::new();
    recording.clip_write(|recorded| {
        expected.push(recorded.is_some());
        CLIP
    });
    recording.file_write(|recorded| {
        expected.push(recorded.is_some());
        FILE
    });
    assert_eq!(expected, [false, false]);
}

#[test]
fn every_recording_call_marks_the_analyzer_processed() {
    let calls: [fn(&mut AnalyzerRecording<()>); 7] = [
        |recording| {
            recording.observe(1, 1, 48_000, 0, false);
        },
        |recording| {
            recording.onset(0, 1.0, 48_000, || false);
        },
        |recording| recording.used(),
        |recording| recording.clip_write(|_| CLIP),
        |recording| recording.file_write(|_| FILE),
        |recording| {
            recording.pcm_state((false, false));
        },
        |recording| {
            recording.pcm_write(1, 1);
        },
    ];
    for call in calls {
        let mut recording = AnalyzerRecording::new(());
        assert!(!recording.processed());
        call(&mut recording);
        assert!(recording.processed());
    }
}

#[test]
fn the_state_trait_reaches_the_recording() {
    let memory = AudioMemory::default();
    let (replay, _) = replay(&memory, &[]);
    let mut recording = AnalyzerRecording::new(String::from("meter"));
    let state: &mut dyn AnalyzerRecordingState = &mut recording;
    assert!(!state.processed());
    assert_eq!(state.identity(), None);
    assert!(state.replace_trace(Some(AnalyzerTrace::replay(42, replay))).is_none());
    assert_eq!(state.identity(), Some(42));
    let typed = state.as_any_mut().downcast_mut::<AnalyzerRecording<String>>().unwrap();
    typed.used();
    assert_eq!(typed.definition(), "meter");
    let state: &dyn AnalyzerRecordingState = &recording;
    assert!(state.processed());
    assert!(
        state
            .as_any()
            .downcast_ref::<AnalyzerRecording<String>>()
            .unwrap()
            .replaying()
    );
    let state: &mut dyn AnalyzerRecordingState = &mut recording;
    assert!(state.replace_trace(None).is_some());
    assert_eq!(state.identity(), None);
}

#[test]
fn captured_observations_reach_the_input_buffer_in_call_order() {
    let memory = AudioMemory::default();
    let buffer = capture_buffer(&memory);
    let mut recording = AnalyzerRecording::new(());
    recording.replace_trace(Some(AnalyzerTrace::capture(&buffer)));
    let id = recording.identity().unwrap();
    let mut other = AnalyzerRecording::new(());
    other.replace_trace(Some(AnalyzerTrace::capture(&buffer)));
    assert_ne!(other.identity(), Some(id));
    assert!(!recording.replaying());
    assert!(recording.observe(BLOCK.samples, BLOCK.channels, BLOCK.sample_rate, BLOCK.dsp_sample, true));
    assert!(recording.onset(300, 0.25, 48_000, || true));
    assert!(!recording.onset(301, 0.5, 48_000, || false));
    assert_eq!(recording.pcm_state((true, false)), (true, false));
    assert_eq!(recording.pcm_write(32, 30), 30);
    recording.clip_write(|recorded| {
        assert_eq!(recorded, None);
        CLIP
    });
    recording.file_write(|recorded| {
        assert_eq!(recorded, None);
        FILE
    });
    let snapshot = buffer.snapshot();
    let recorded: Vec<_> = snapshot
        .analyzers
        .iter()
        .map(|observation| {
            assert_eq!(observation.analyzer, id);
            observation.event
        })
        .collect();
    assert_eq!(
        recorded,
        [
            RecordedAnalyzerEvent::Block(BLOCK),
            onset(300, 0.25, true),
            onset(301, 0.5, false),
            RecordedAnalyzerEvent::PcmState {
                closed: true,
                finished: false,
            },
            RecordedAnalyzerEvent::PcmWrite {
                frames: 32,
                accepted: 30,
            },
            RecordedAnalyzerEvent::ClipWrite(CLIP),
            RecordedAnalyzerEvent::FileWrite(FILE),
        ]
    );
    assert!(snapshot.streams.is_empty());
    assert_eq!(snapshot.missed, 0);
}

#[test]
fn replay_hands_back_every_recorded_observation() {
    let memory = AudioMemory::default();
    let events = [
        RecordedAnalyzerEvent::Block(BLOCK),
        onset(300, 0.25, true),
        onset(301, 0.5, false),
        RecordedAnalyzerEvent::PcmState {
            closed: true,
            finished: false,
        },
        RecordedAnalyzerEvent::PcmWrite {
            frames: 32,
            accepted: 30,
        },
        RecordedAnalyzerEvent::ClipWrite(CLIP),
        RecordedAnalyzerEvent::FileWrite(FILE),
    ];
    let (replay, failure) = replay(&memory, &events);
    let recorded: Vec<_> = replay
        .observations()
        .iter()
        .map(|observation| observation.event)
        .collect();
    assert_eq!(recorded, events);
    let mut recording = replaying(&replay);
    assert!(recording.replaying());
    assert_eq!(recording.identity(), Some(REPLAYED));
    assert!(!replay.complete());
    assert!(recording.observe(
        BLOCK.samples,
        BLOCK.channels,
        BLOCK.sample_rate,
        BLOCK.dsp_sample,
        false
    ));
    assert!(recording.onset(300, 0.25, 48_000, || true));
    assert!(!recording.onset(301, 0.5, 48_000, || panic!("a rejected onset is not sent again")));
    assert_eq!(recording.pcm_state((false, false)), (true, false));
    assert_eq!(recording.pcm_write(32, 40), 30);
    recording.clip_write(|recorded| recorded.unwrap());
    recording.file_write(|recorded| recorded.unwrap());
    assert!(replay.complete());
    assert!(!failure.failed());
}

#[test]
fn an_empty_replay_is_complete_until_it_is_read() {
    let memory = AudioMemory::default();
    let (replay, failure) = replay(&memory, &[]);
    assert!(replay.complete());
    let mut recording = replaying(&replay);
    assert!(!recording.observe(1, 1, 48_000, 0, true));
    assert!(!replay.complete());
    assert!(failure.failed());
}

#[test]
fn replay_fails_on_every_divergent_read() {
    let memory = AudioMemory::default();
    let pcm_state = RecordedAnalyzerEvent::PcmState {
        closed: false,
        finished: true,
    };
    let pcm_write = RecordedAnalyzerEvent::PcmWrite {
        frames: 32,
        accepted: 30,
    };
    type Read = fn(&mut AnalyzerRecording<&'static str>);
    let cases: [(RecordedAnalyzerEvent, Read); 12] = [
        (RecordedAnalyzerEvent::Block(BLOCK), |recording| {
            assert!(!recording.observe(
                BLOCK.samples + 1,
                BLOCK.channels,
                BLOCK.sample_rate,
                BLOCK.dsp_sample,
                true
            ));
        }),
        (RecordedAnalyzerEvent::Block(BLOCK), |recording| {
            assert!(!recording.observe(
                BLOCK.samples,
                BLOCK.channels,
                BLOCK.sample_rate,
                BLOCK.dsp_sample + 1,
                true
            ));
        }),
        (pcm_write, |recording| {
            assert!(!recording.observe(BLOCK.samples, BLOCK.channels, BLOCK.sample_rate, BLOCK.dsp_sample, true));
        }),
        (onset(300, 0.25, true), |recording| {
            assert!(!recording.onset(300, 0.25, 48_000, || false));
        }),
        (onset(300, 0.25, true), |recording| {
            assert!(!recording.onset(300, 0.5, 48_000, || true));
        }),
        (pcm_state, |recording| {
            assert!(!recording.onset(300, 0.25, 48_000, || true));
        }),
        (pcm_state, |recording| {
            assert_eq!(recording.pcm_state((true, false)), (true, true));
        }),
        (pcm_write, |recording| {
            assert_eq!(recording.pcm_state((false, false)), (true, true));
        }),
        (pcm_write, |recording| assert_eq!(recording.pcm_write(31, 40), 0)),
        (pcm_write, |recording| assert_eq!(recording.pcm_write(32, 29), 0)),
        (RecordedAnalyzerEvent::ClipWrite(CLIP), |recording| {
            recording.clip_write(|recorded| RecordedClipWrite {
                accepted: 0,
                ..recorded.unwrap()
            });
        }),
        (RecordedAnalyzerEvent::ClipWrite(CLIP), |recording| {
            recording.file_write(|recorded| {
                assert_eq!(recorded, None);
                FILE
            });
        }),
    ];
    for (event, read) in cases {
        let (replay, failure) = replay(&memory, &[event]);
        let mut recording = replaying(&replay);
        read(&mut recording);
        assert!(failure.failed(), "{event:?}");
        assert!(replay.complete());
    }
}

#[test]
fn replayed_pcm_state_may_only_add_closure() {
    let memory = AudioMemory::default();
    for (native, recorded) in [
        ((false, false), (true, true)),
        ((true, true), (true, true)),
        ((false, true), (false, true)),
    ] {
        let event = RecordedAnalyzerEvent::PcmState {
            closed: recorded.0,
            finished: recorded.1,
        };
        let (replay, failure) = replay(&memory, &[event]);
        let mut recording = replaying(&replay);
        assert_eq!(recording.pcm_state(native), recorded);
        assert!(!failure.failed());
    }
}
