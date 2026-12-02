use super::*;
use acacia_profiler::{PhaseTimings, SpanRecord, SystemTiming};
use std::time::Duration;

fn phases(update_us: f64, render_us: f64) -> PhaseTimings {
    PhaseTimings {
        early_update: Duration::ZERO,
        fixed_update: Duration::ZERO,
        update: Duration::from_secs_f64(update_us / 1_000_000.0),
        late_update: Duration::ZERO,
        pre_render: Duration::ZERO,
        render: Duration::from_secs_f64(render_us / 1_000_000.0),
        post_render: Duration::ZERO,
        fixed_update_iterations: 0,
    }
}

fn detail() -> ProfilerFrame {
    ProfilerFrame {
        frame_number: 42,
        total_us: 16_000.0,
        dropped_spans: 0,
        phases: phases(4000.0, 10000.0),
        systems: vec![
            SystemTiming {
                name: "movement".into(),
                phase: "Update".into(),
                start_us: 0.0,
                duration_us: 1500.0,
                thread_index: 0,
                exclusive: false,
            },
            SystemTiming {
                name: "render_prep".into(),
                phase: "PreRender".into(),
                start_us: 1500.0,
                duration_us: 3000.0,
                thread_index: 0,
                exclusive: false,
            },
        ],
        spans: vec![
            SpanRecord {
                name: "ai".into(),
                start_us: 0.0,
                duration_us: 900.0,
                depth: 0,
                thread_id: 0,
            },
            SpanRecord {
                name: "pathfind".into(),
                start_us: 0.0,
                duration_us: 400.0,
                depth: 1,
                thread_id: 0,
            },
        ],
        counters: vec![],
        gauges: vec![],
        gpu_passes: vec![],
    }
}

#[test]
fn frame_summary_rows_normalize_mark_budget_and_selection() {
    let summaries = vec![
        ProfilerFrameSummary {
            frame_number: 1,
            total_us: 8_000.0,
        },
        ProfilerFrameSummary {
            frame_number: 2,
            total_us: 20_000.0,
        },
    ];
    let rows = frame_summary_rows(&summaries, Some(2));
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].frame, 1);
    // Tallest frame fills the bar; others scale against it.
    assert!((rows[1].height_frac - 1.0).abs() < 1e-6);
    assert!((rows[0].height_frac - 0.4).abs() < 1e-6);
    assert!(!rows[0].over_budget);
    assert!(rows[1].over_budget);
    assert!(rows[1].selected);
    assert!(!rows[0].selected);
}

#[test]
fn frame_selection_preserves_the_full_capture_identity() {
    let frame = u64::MAX - 1;
    let rows = frame_summary_rows(
        &[ProfilerFrameSummary {
            frame_number: frame,
            total_us: 10.0,
        }],
        Some(frame),
    );
    assert_eq!(rows[0].frame, frame);
    assert!(rows[0].selected);
}

#[test]
fn phase_rows_cover_seven_phases_with_longest_full_bar() {
    let rows = phase_rows(&detail());
    assert_eq!(rows.len(), 7);
    let render = rows.iter().find(|r| r.name.as_str() == "Render").unwrap();
    assert!((render.frac - 1.0).abs() < 1e-6);
    assert_eq!(render.ms_text.as_str(), "10.000 ms");
    let update = rows.iter().find(|r| r.name.as_str() == "Update").unwrap();
    assert!((update.frac - 0.4).abs() < 1e-6);
}

#[test]
fn system_rows_sorted_longest_first_and_normalized() {
    let rows = system_rows(&detail());
    assert_eq!(rows[0].name.as_str(), "render_prep");
    assert!((rows[0].frac - 1.0).abs() < 1e-6);
    assert!((rows[1].frac - 0.5).abs() < 1e-6);
    assert_eq!(rows[0].ms_text.as_str(), "3.000 ms");
}

#[test]
fn span_rows_preserve_depth_and_order() {
    let rows = span_rows(&detail());
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].depth, 0);
    assert_eq!(rows[1].name.as_str(), "pathfind");
    assert_eq!(rows[1].depth, 1);
}

#[test]
fn gpu_pass_rows_empty_when_none_captured() {
    assert!(gpu_pass_rows(&detail()).is_empty());
}

#[test]
fn profiler_status_reports_frame_ms_and_fps() {
    let status = profiler_status(&detail());
    assert!(status.contains("Frame 42"), "got {status:?}");
    assert!(status.contains("16.00 ms"), "got {status:?}");
    assert!(status.contains("fps"), "got {status:?}");
}
