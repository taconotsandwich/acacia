use acacia_profiler::{FrameDetail, FrameSummary};
const FRAME_BUDGET_US: f64 = 16_600.0;

#[derive(Clone, Debug, PartialEq)]
pub struct FrameSummaryRow {
    pub frame: i32,
    pub height_frac: f32,
    pub over_budget: bool,
    pub selected: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PhaseRow {
    pub name: String,
    pub ms_text: String,
    pub frac: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SystemRow {
    pub name: String,
    pub phase: String,
    pub ms_text: String,
    pub frac: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SpanRow {
    pub name: String,
    pub depth: i32,
    pub ms_text: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GpuPassRow {
    pub name: String,
    pub ms_text: String,
}

/// Format microseconds as a millisecond string (us-precision, so sub-ms systems
/// remain legible).
fn fmt_ms(us: f64) -> String {
    format!("{:.3} ms", us / 1000.0)
}

/// Timeline bars for the recent frames. Heights normalize to the tallest frame
/// in the window; over-budget frames flag red; `selected` marks the pinned bar.
pub fn frame_summary_rows(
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
pub fn phase_rows(detail: &FrameDetail) -> Vec<PhaseRow> {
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
            name: String::from(name),
            ms_text: String::from(fmt_ms(us)),
            frac: (us / max_us).clamp(0.0, 1.0) as f32,
        })
        .collect()
}

/// Per-system timings, longest-first, bars normalized to the longest system.
pub fn system_rows(detail: &FrameDetail) -> Vec<SystemRow> {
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
            name: String::from(s.name.as_str()),
            phase: String::from(s.phase.as_str()),
            ms_text: String::from(fmt_ms(s.duration_us)),
            frac: (s.duration_us / max_us).clamp(0.0, 1.0) as f32,
        })
        .collect()
}

/// Custom spans in recorded order, depth preserved for tree indentation.
pub fn span_rows(detail: &FrameDetail) -> Vec<SpanRow> {
    detail
        .spans
        .iter()
        .map(|s| SpanRow {
            name: String::from(s.name.as_str()),
            depth: s.depth as i32,
            ms_text: String::from(fmt_ms(s.duration_us)),
        })
        .collect()
}

/// GPU pass timings.
pub fn gpu_pass_rows(detail: &FrameDetail) -> Vec<GpuPassRow> {
    detail
        .gpu_passes
        .iter()
        .map(|p| GpuPassRow {
            name: String::from(p.name.as_str()),
            ms_text: String::from(fmt_ms(p.duration_us)),
        })
        .collect()
}

/// Selected-frame summary line, e.g. "Frame 1234 | 16.20 ms (61 fps)".
pub fn profiler_status(detail: &FrameDetail) -> String {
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

#[cfg(test)]
#[path = "tests/profiler_projection.rs"]
mod tests;
