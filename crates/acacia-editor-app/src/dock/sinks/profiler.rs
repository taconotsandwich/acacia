use acacia_editor_host::profiler_projection::*;
use acacia_profiler::ProfilerSnapshot;
use slint::SharedString;

use super::{vec_model, BridgeSurface};
use crate::{FrameSummaryRow, GpuPassRow, PhaseRow, SpanRow, SystemRow};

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
    profiler.set_frame_summary_rows(vec_model(
        frame_summary_rows(&snap.summaries, selected)
            .into_iter()
            .map(Into::into)
            .collect(),
    ));

    match snap.selected_detail.as_ref() {
        Some(detail) => {
            profiler.set_phase_rows(vec_model(
                phase_rows(detail).into_iter().map(Into::into).collect(),
            ));
            profiler.set_system_rows(vec_model(
                system_rows(detail).into_iter().map(Into::into).collect(),
            ));
            profiler.set_span_rows(vec_model(
                span_rows(detail).into_iter().map(Into::into).collect(),
            ));
            profiler.set_gpu_pass_rows(vec_model(
                gpu_pass_rows(detail).into_iter().map(Into::into).collect(),
            ));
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

impl From<acacia_editor_host::profiler_projection::FrameSummaryRow> for FrameSummaryRow {
    fn from(row: acacia_editor_host::profiler_projection::FrameSummaryRow) -> Self {
        Self {
            frame: row.frame.to_string().into(),
            height_frac: row.height_frac,
            over_budget: row.over_budget,
            selected: row.selected,
        }
    }
}
impl From<acacia_editor_host::profiler_projection::PhaseRow> for PhaseRow {
    fn from(row: acacia_editor_host::profiler_projection::PhaseRow) -> Self {
        Self {
            name: row.name.into(),
            ms_text: row.ms_text.into(),
            frac: row.frac,
        }
    }
}
impl From<acacia_editor_host::profiler_projection::SystemRow> for SystemRow {
    fn from(row: acacia_editor_host::profiler_projection::SystemRow) -> Self {
        Self {
            name: row.name.into(),
            phase: row.phase.into(),
            ms_text: row.ms_text.into(),
            frac: row.frac,
        }
    }
}
impl From<acacia_editor_host::profiler_projection::SpanRow> for SpanRow {
    fn from(row: acacia_editor_host::profiler_projection::SpanRow) -> Self {
        Self {
            name: row.name.into(),
            depth: row.depth,
            ms_text: row.ms_text.into(),
        }
    }
}
impl From<acacia_editor_host::profiler_projection::GpuPassRow> for GpuPassRow {
    fn from(row: acacia_editor_host::profiler_projection::GpuPassRow) -> Self {
        Self {
            name: row.name.into(),
            ms_text: row.ms_text.into(),
        }
    }
}
