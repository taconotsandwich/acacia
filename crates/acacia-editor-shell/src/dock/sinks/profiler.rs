use acacia_profiler::{FrameDetail, FrameSummary, ProfilerSnapshot};
use slint::SharedString;

use super::{vec_model, BridgeSurface};
use crate::{FrameSummaryRow, GpuPassRow, PhaseRow, SpanRow, SystemRow};

const FRAME_BUDGET_US: f64 = 16_600.0;

/// Push a profiler snapshot into the panel's contract models. `follow_live`/
/// `enabled` re-assert the control checkboxes each tick so they track the
/// shell's state. The Profiler panel (wherever it is docked) reads these
/// directly.
pub fn sync_profiler(
    window: &impl BridgeSurface,
    snap: &ProfilerSnapshot,
    follow_live: bool,
    enabled: bool,
) {
    let surfaces = window.panel_surfaces();
    let profiler = surfaces.profiler();
    let selected = snap.selected_detail.as_ref().map(|d| d.frame_number);
    profiler.set_frame_summary_rows(vec_model(frame_summary_rows(&snap.summaries, selected)));

    match snap.selected_detail.as_ref() {
        Some(detail) => {
            profiler.set_phase_rows(vec_model(phase_rows(detail)));
            profiler.set_system_rows(vec_model(system_rows(detail)));
            profiler.set_span_rows(vec_model(span_rows(detail)));
            profiler.set_gpu_pass_rows(vec_model(gpu_pass_rows(detail)));
            profiler.set_profiler_status(SharedString::from(profiler_status(detail)));
        }
        None => {
            profiler.set_phase_rows(vec_model(Vec::<PhaseRow>::new()));
            profiler.set_system_rows(vec_model(Vec::<SystemRow>::new()));
            profiler.set_span_rows(vec_model(Vec::<SpanRow>::new()));
            profiler.set_gpu_pass_rows(vec_model(Vec::<GpuPassRow>::new()));
            profiler.set_profiler_status(SharedString::from("No frames captured"));
        }
    }

    profiler.set_profiler_follow_live(follow_live);
    profiler.set_profiler_enabled(enabled);
}

/// Format microseconds as a millisecond string (us-precision, so sub-ms systems
/// remain legible).
fn fmt_ms(us: f64) -> String {
    format!("{:.3} ms", us / 1000.0)
}

/// Timeline bars for the recent frames. Heights normalize to the tallest frame
/// in the window; over-budget frames flag red; `selected` marks the pinned bar.
pub(super) fn frame_summary_rows(
    summaries: &[FrameSummary],
    selected: Option<u64>,
) -> Vec<FrameSummaryRow> {
    let max_us = summaries
        .iter()
        .map(|s| s.total_us)
        .fold(0.0_f64, f64::max)
        .max(1.0);
    summaries
        .iter()
        .map(|s| FrameSummaryRow {
            frame: s.frame_number as i32,
            height_frac: (s.total_us / max_us).clamp(0.0, 1.0) as f32,
            over_budget: s.total_us > FRAME_BUDGET_US,
            selected: selected == Some(s.frame_number),
        })
        .collect()
}

/// The 7 scheduler phases with bars normalized to the longest phase.
pub(super) fn phase_rows(detail: &FrameDetail) -> Vec<PhaseRow> {
    let max_us = detail
        .phases
        .iter()
        .map(|(_, us)| us)
        .fold(0.0_f64, f64::max)
        .max(1.0);
    detail
        .phases
        .iter()
        .map(|(name, us)| PhaseRow {
            name: SharedString::from(name),
            ms_text: SharedString::from(fmt_ms(us)),
            frac: (us / max_us).clamp(0.0, 1.0) as f32,
        })
        .collect()
}

/// Per-system timings, longest-first, bars normalized to the longest system.
pub(super) fn system_rows(detail: &FrameDetail) -> Vec<SystemRow> {
    let mut systems = detail.systems.clone();
    systems.sort_by(|a, b| {
        b.duration_us
            .partial_cmp(&a.duration_us)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let max_us = systems
        .iter()
        .map(|s| s.duration_us)
        .fold(0.0_f64, f64::max)
        .max(1.0);
    systems
        .iter()
        .map(|s| SystemRow {
            name: SharedString::from(s.name.as_str()),
            phase: SharedString::from(s.phase.as_str()),
            ms_text: SharedString::from(fmt_ms(s.duration_us)),
            frac: (s.duration_us / max_us).clamp(0.0, 1.0) as f32,
        })
        .collect()
}

/// Custom spans in recorded order, depth preserved for tree indentation.
pub(super) fn span_rows(detail: &FrameDetail) -> Vec<SpanRow> {
    detail
        .spans
        .iter()
        .map(|s| SpanRow {
            name: SharedString::from(s.name.as_str()),
            depth: s.depth as i32,
            ms_text: SharedString::from(fmt_ms(s.duration_us)),
        })
        .collect()
}

/// GPU pass timings.
pub(super) fn gpu_pass_rows(detail: &FrameDetail) -> Vec<GpuPassRow> {
    detail
        .gpu_passes
        .iter()
        .map(|p| GpuPassRow {
            name: SharedString::from(p.name.as_str()),
            ms_text: SharedString::from(fmt_ms(p.duration_us)),
        })
        .collect()
}

/// Selected-frame summary line, e.g. "Frame 1234 | 16.20 ms (61 fps)".
pub(super) fn profiler_status(detail: &FrameDetail) -> String {
    let ms = detail.total_us / 1000.0;
    let fps = if detail.total_us > 0.0 {
        1_000_000.0 / detail.total_us
    } else {
        0.0
    };
    format!(
        "Frame {} | {:.2} ms ({:.0} fps)",
        detail.frame_number, ms, fps
    )
}
