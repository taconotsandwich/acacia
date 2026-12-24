use std::time::Duration;

use super::*;
use crate::data::{CounterRecord, GaugeRecord, GpuPassTiming, PhaseTimings, ProfilerFrame, SpanRecord, SystemTiming};

fn frame_with_data(frame_number: u64) -> ProfilerFrame {
    ProfilerFrame {
        frame_number,
        total_us: 16666.0,
        dropped_spans: 0,
        phases: PhaseTimings {
            early_update: Duration::from_micros(50),
            fixed_update: Duration::from_micros(3000),
            update: Duration::from_micros(4000),
            late_update: Duration::from_micros(200),
            pre_render: Duration::from_micros(800),
            render: Duration::from_micros(7000),
            post_render: Duration::from_micros(450),
            fixed_update_iterations: 1,
        },
        systems: vec![
            SystemTiming {
                name: "physics".to_string(),
                phase: "FixedUpdate".to_string(),
                start_us: 60.0,
                duration_us: 2800.0,
                thread_index: 0,
                exclusive: true,
            },
            SystemTiming {
                name: "movement".to_string(),
                phase: "Update".to_string(),
                start_us: 3100.0,
                duration_us: 1500.0,
                thread_index: 2,
                exclusive: false,
            },
        ],
        spans: vec![SpanRecord {
            name: "ai_tick".to_string(),
            start_us: 3200.0,
            duration_us: 400.0,
            depth: 0,
            thread_id: 66,
        }],
        counters: vec![CounterRecord {
            name: "tween_playbacks".to_string(),
            value: 12,
        }],
        gauges: vec![GaugeRecord {
            name: "gpu.pso_hits".to_string(),
            value: 64.0,
        }],
        gpu_passes: vec![GpuPassTiming {
            name: "main_pass".to_string(),
            duration_us: 4200.0,
        }],
    }
}

#[test]
fn export_produces_valid_json() {
    let mut state = ProfilerState::new(100);
    state.push(ProfilerFrame {
        frame_number: 1,
        total_us: 10000.0,
        dropped_spans: 0,
        phases: PhaseTimings {
            early_update: Duration::from_micros(100),
            update: Duration::from_micros(5000),
            render: Duration::from_micros(4900),
            ..Default::default()
        },
        systems: vec![SystemTiming {
            name: "move".to_string(),
            phase: "Update".to_string(),
            start_us: 120.0,
            duration_us: 2000.0,
            thread_index: 3,
            exclusive: false,
        }],
        spans: vec![SpanRecord {
            name: "ai".to_string(),
            start_us: 200.0,
            duration_us: 500.0,
            depth: 0,
            thread_id: 65,
        }],
        counters: vec![CounterRecord {
            name: "draws".to_string(),
            value: 7,
        }],
        gauges: vec![GaugeRecord {
            name: "mem".to_string(),
            value: 512.0,
        }],
        gpu_passes: vec![GpuPassTiming {
            name: "shadow".to_string(),
            duration_us: 1500.0,
        }],
    });

    let json = export_chrome_trace(&state, None);
    let parsed: Vec<serde_json::Value> = serde_json::from_str(&json).unwrap();
    assert!(!parsed.is_empty());

    let system = parsed.iter().find(|e| e["name"] == "move").unwrap();
    assert_eq!(system["tid"], 13);
    assert_eq!(system["ts"], 120.0);

    let span = parsed.iter().find(|e| e["name"] == "ai").unwrap();
    assert_eq!(span["tid"], 101);

    let gpu = parsed.iter().find(|e| e["name"] == "shadow").unwrap();
    assert_eq!(gpu["pid"], 2);
    assert_eq!(gpu["tid"], 0);

    let counter = parsed.iter().find(|e| e["name"] == "draws").unwrap();
    assert_eq!(counter["ph"], "C");
    assert_eq!(counter["args"]["value"], 7);

    let gauge = parsed.iter().find(|e| e["name"] == "mem").unwrap();
    assert_eq!(gauge["ph"], "C");
    assert_eq!(gauge["args"]["value"], 512.0);
}

#[test]
fn export_respects_inclusive_frame_range() {
    let mut state = ProfilerState::new(10);
    state.push(frame_with_data(1));
    state.push(frame_with_data(2));
    state.push(frame_with_data(3));

    let json = export_chrome_trace(
        &state,
        Some(ProfilerFrameRange {
            start_frame: 2,
            end_frame: 2,
        }),
    );
    let parsed: Vec<serde_json::Value> = serde_json::from_str(&json).unwrap();
    let expected_base = 16666.0;
    assert!(parsed.iter().all(|e| e["ts"].as_f64().unwrap() >= expected_base));
    assert_eq!(parsed.iter().filter(|e| e["name"] == "EarlyUpdate").count(), 1);
}

#[test]
fn frames_of_different_lengths_follow_each_other() {
    let mut state = ProfilerState::new(10);
    for (frame_number, total_us) in [(7, 30_000.0), (8, 10_000.0), (9, 20_000.0)] {
        state.push(ProfilerFrame {
            total_us,
            ..frame_with_data(frame_number)
        });
    }

    let json = export_chrome_trace(&state, None);

    let parsed: Vec<serde_json::Value> = serde_json::from_str(&json).unwrap();
    let starts: Vec<f64> = parsed
        .iter()
        .filter(|event| event["name"] == "EarlyUpdate")
        .map(|event| event["ts"].as_f64().unwrap())
        .collect();
    assert_eq!(starts, [0.0, 30_000.0, 40_000.0]);
}

#[test]
fn export_empty_state() {
    let state = ProfilerState::new(100);
    let json = export_chrome_trace(&state, None);
    let parsed: Vec<serde_json::Value> = serde_json::from_str(&json).unwrap();
    assert!(parsed.is_empty());
}

#[test]
fn trace_export_insta() {
    let mut state = ProfilerState::new(100);
    state.push(frame_with_data(42));
    let json = export_chrome_trace(&state, None);
    let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
    insta::assert_json_snapshot!(parsed);
}
