
use super::*;
use std::time::Duration;

use crate::data::{FrameRecord, PhaseTimings, SpanRecord, SystemTiming};

fn dur_us(us: f64) -> Duration {
    Duration::from_secs_f64(us / 1_000_000.0)
}

#[test]
fn export_produces_valid_json() {
    let mut state = ProfilerState::new(100);
    state.push(FrameRecord {
        frame_number: 0,
        total_us: 16666.0,
        phases: PhaseTimings {
            early_update: dur_us(100.0),
            fixed_update: dur_us(0.0),
            update: dur_us(5000.0),
            late_update: dur_us(0.0),
            pre_render: dur_us(0.0),
            render: dur_us(10000.0),
            post_render: dur_us(0.0),
            fixed_update_iterations: 0,
        },
        systems: vec![SystemTiming {
            name: "movement".to_string(),
            phase: "Update".to_string(),
            duration_us: 150.0,
            thread_index: 0,
        }],
        spans: vec![SpanRecord {
            name: "custom_scope".to_string(),
            start_us: 500.0,
            duration_us: 200.0,
            depth: 0,
            thread_id: 42,
        }],
        gpu_passes: vec![],
    });

    let json = export_chrome_trace(&state);
    let parsed: Vec<serde_json::Value> = serde_json::from_str(&json).unwrap();
    assert!(!parsed.is_empty());

    let phase_events: Vec<_> = parsed.iter().filter(|e| e["cat"] == "phase").collect();
    assert!(!phase_events.is_empty());

    let sys_events: Vec<_> = parsed.iter().filter(|e| e["cat"] == "system").collect();
    assert_eq!(sys_events.len(), 1);
    assert_eq!(sys_events[0]["name"], "movement");
}

#[test]
fn export_empty_state() {
    let state = ProfilerState::new(100);
    let json = export_chrome_trace(&state);
    let parsed: Vec<serde_json::Value> = serde_json::from_str(&json).unwrap();
    assert!(parsed.is_empty());
}

#[test]
fn trace_export_insta() {
    let mut state = ProfilerState::new(100);
    state.push(FrameRecord {
        frame_number: 42,
        total_us: 16666.0,
        phases: PhaseTimings {
            early_update: dur_us(50.0),
            fixed_update: dur_us(3000.0),
            update: dur_us(4000.0),
            late_update: dur_us(200.0),
            pre_render: dur_us(800.0),
            render: dur_us(7000.0),
            post_render: dur_us(450.0),
            fixed_update_iterations: 0,
        },
        systems: vec![
            SystemTiming {
                name: "physics".to_string(),
                phase: "FixedUpdate".to_string(),
                duration_us: 2800.0,
                thread_index: 0,
            },
            SystemTiming {
                name: "movement".to_string(),
                phase: "Update".to_string(),
                duration_us: 1500.0,
                thread_index: 0,
            },
        ],
        spans: vec![],
        gpu_passes: vec![],
    });

    let json = export_chrome_trace(&state);
    let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
    insta::assert_json_snapshot!(parsed);
}
