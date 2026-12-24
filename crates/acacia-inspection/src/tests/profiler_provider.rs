use acacia_app::App;
use acacia_profiler::{CounterRecord, PhaseTimings, ProfilerConfig, ProfilerDetailLevel, ProfilerFrame};

use super::*;
use crate::{InspectionRegistry, InspectionRequest, PlaySessionId};

#[test]
fn profiler_plugin_registers_and_drives_profiler_provider() {
    let mut app = App::new();
    app.add_plugin(ProfilerInspectionPlugin);
    let registry = InspectionRegistry::from_world(&app.world);
    assert!(registry.domains().contains(&PROFILER_INSPECTION_DOMAIN));
    registry.prepare(&mut app);
    let session = PlaySessionId::fresh();

    app.world.resource_mut::<ProfilerStateRes>().0.push(ProfilerFrame {
        frame_number: 10,
        total_us: 2_500.0,
        dropped_spans: 0,
        phases: PhaseTimings::default(),
        systems: vec![],
        spans: vec![],
        counters: vec![],
        gauges: vec![],
        gpu_passes: vec![],
    });
    app.world.resource_mut::<ProfilerStateRes>().0.push(ProfilerFrame {
        frame_number: 11,
        total_us: 3_000.0,
        dropped_spans: 0,
        phases: PhaseTimings::default(),
        systems: vec![],
        spans: vec![],
        counters: vec![],
        gauges: vec![],
        gpu_passes: vec![],
    });

    let snapshot_reply = registry
        .answer_capture(
            Some(session),
            11,
            InspectionRequest {
                session,
                domain: PROFILER_INSPECTION_DOMAIN.to_owned(),
                query: Vec::new(),
            },
            &app.world,
        )
        .unwrap();
    let ProfilerInspectionReply::Snapshot { config, snapshot } = decode_reply(&snapshot_reply.records).unwrap() else {
        panic!("expected Snapshot reply");
    };
    assert!(!config.enabled);
    assert_eq!(snapshot.summaries.len(), 2);
    assert_eq!(snapshot.selected_frame.unwrap().frame_number, 11);

    let updated = ProfilerConfig {
        enabled: true,
        detail_level: ProfilerDetailLevel::Detailed,
        gpu_profiling: true,
        ring_buffer_capacity: 128,
    };
    let cmd_reply = registry
        .answer_command(
            Some(session),
            11,
            InspectionRequest {
                session,
                domain: PROFILER_INSPECTION_DOMAIN.to_owned(),
                query: encode_command(&ProfilerInspectionCommand::SetConfig {
                    config: updated.clone(),
                })
                .unwrap(),
            },
            &mut app.world,
        )
        .unwrap();
    let ProfilerInspectionReply::Config { config: readback } = decode_reply(&cmd_reply.records).unwrap() else {
        panic!("expected Config reply");
    };
    assert!(readback.enabled);
    assert!(readback.gpu_profiling);
    assert_eq!(readback.detail_level, ProfilerDetailLevel::Detailed);
    assert_eq!(readback.ring_buffer_capacity, 128);

    let range_reply = registry
        .answer_capture(
            Some(session),
            11,
            InspectionRequest {
                session,
                domain: PROFILER_INSPECTION_DOMAIN.to_owned(),
                query: encode_query(&ProfilerInspectionQuery::GetFrames {
                    start_frame: 10,
                    end_frame: 10,
                })
                .unwrap(),
            },
            &app.world,
        )
        .unwrap();
    let ProfilerInspectionReply::Frames { frames } = decode_reply(&range_reply.records).unwrap() else {
        panic!("expected Frames reply");
    };
    assert_eq!(frames.len(), 1);
    assert_eq!(frames[0].frame_number, 10);

    registry
        .answer_command(
            Some(session),
            11,
            InspectionRequest {
                session,
                domain: PROFILER_INSPECTION_DOMAIN.to_owned(),
                query: encode_command(&ProfilerInspectionCommand::Clear).unwrap(),
            },
            &mut app.world,
        )
        .unwrap();
    assert!(app.world.resource::<ProfilerStateRes>().0.is_empty());
}

fn frame_of(frame_number: u64, records: usize) -> ProfilerFrame {
    ProfilerFrame {
        frame_number,
        total_us: 1_000.0,
        dropped_spans: 0,
        phases: PhaseTimings::default(),
        systems: vec![],
        spans: vec![],
        counters: vec![
            CounterRecord {
                name: "draws".to_owned(),
                value: 1,
            };
            records
        ],
        gauges: vec![],
        gpu_passes: vec![],
    }
}

fn numbers_in_range(state: &ProfilerState, start_frame: u64, end_frame: u64) -> Vec<u64> {
    frames_in_range(state, start_frame, end_frame)
        .iter()
        .map(|frame| frame.frame_number)
        .collect()
}

#[test]
fn an_answer_holds_the_oldest_frames_that_fit_in_it() {
    let half = MAX_FRAME_RECORDS / 2;
    let mut state = ProfilerState::new(10);
    for (frame_number, records) in [(5, half), (6, half), (7, 1), (8, half)] {
        state.push(frame_of(frame_number, records));
    }

    assert_eq!(numbers_in_range(&state, 0, u64::MAX), [5, 6]);
    assert_eq!(numbers_in_range(&state, 7, u64::MAX), [7, 8]);
    assert!(numbers_in_range(&state, 9, u64::MAX).is_empty());
}

#[test]
fn a_frame_too_long_for_an_answer_with_others_has_its_own() {
    let mut state = ProfilerState::new(10);
    for frame_number in 1..=2 {
        state.push(frame_of(frame_number, MAX_FRAME_RECORDS + 1));
    }

    assert_eq!(numbers_in_range(&state, 1, 2), [1]);
    assert_eq!(numbers_in_range(&state, 2, 2), [2]);
}
