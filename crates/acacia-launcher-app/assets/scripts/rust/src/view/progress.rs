//! The startup progress panel: how far the editor opening the selected
//! project has got, step by step. It takes the inspector's place while the
//! start is under way, and after it went wrong.

use acacia_launcher::launch::progress::StepState;
use acacia_launcher::presentation::opening::{ItemCount, OpeningPanel, clock, duration, opening_panel, shows_opening};
use acacia_launcher::project::ProjectInfo;
use acacia_ui_mount::dom::UICollectionRow;

use super::View;
use crate::state::LauncherState;

pub(super) fn show(view: &mut View, state: &LauncherState, now_ms: u64) {
    let selection = state.controller.selection();
    let panel = selection.and_then(|project| panel(state, project, now_ms));
    view.flag("opening", panel.is_some());
    view.flag("inspecting", panel.is_none());
    let log = selection.and_then(|project| state.controller.startup_log(&project.path));
    view.flag("opening-has-log", log.is_some());
    // How fresh the editor's word is, while the selected project opens.
    view.text(
        "status-detail",
        panel
            .as_ref()
            .filter(|panel| panel.failure.is_none())
            .map_or_else(String::new, |panel| panel.updated.clone()),
    );
    view.text(
        "status-tone",
        match &panel {
            Some(panel) if panel.failure.is_some() => "is-failed",
            Some(_) => "is-opening",
            None => "",
        },
    );
    let Some(panel) = panel else {
        return;
    };
    view.text("opening-heading", panel.heading);
    view.flag("opening-started", panel.started);
    view.text("opening-elapsed", clock(panel.elapsed_ms));
    view.flag("opening-under-way", panel.failure.is_none());
    view.text("opening-summary", panel.summary);
    view.flag("opening-attached", panel.attached);
    view.flag("opening-cancellable", panel.cancellable);
    view.flag("opening-is-quiet", panel.quiet.is_some());
    view.text("opening-quiet", panel.quiet.unwrap_or_default());
    view.flag("opening-has-current", panel.current.is_some());
    let current = panel.current.unwrap_or_default();
    view.flag("current-known", current.fraction.is_some());
    view.flag("current-unknown", current.fraction.is_none());
    view.number("current-fraction", current.fraction.unwrap_or(0.0).into());
    view.text("current-title", current.title);
    view.text("current-detail", current.detail);
    view.flag("current-has-item", current.count.is_some() || !current.item.is_empty());
    view.text(
        "current-count",
        current.count.map(ItemCount::display).unwrap_or_default(),
    );
    view.text("current-item", current.item);
    let failure = panel.failure;
    view.flag("opening-failed", failure.is_some());
    view.flag(
        "opening-stoppable",
        failure.as_ref().is_some_and(|failure| failure.stop_editor),
    );
    let blocked = failure.as_ref().and_then(|failure| failure.retry_blocked);
    view.flag("can-retry", failure.is_some() && blocked.is_none());
    view.flag("retry-is-blocked", blocked.is_some());
    view.text("retry-blocked", blocked.unwrap_or_default());
    let (reason, at, log_tail) = failure
        .map(|failure| (failure.reason, failure.at.unwrap_or_default(), failure.log_tail))
        .unwrap_or_default();
    view.flag("failure-has-reason", !reason.is_empty());
    view.text("failure-reason", reason);
    view.flag("failure-has-at", !at.is_empty());
    view.text("failure-at", at);
    view.flag("failure-has-log", !log_tail.is_empty());
    view.text("failure-log", log_tail);
    view.rows(
        "opening-segments",
        panel
            .segments
            .iter()
            .enumerate()
            .map(|(index, segment)| {
                UICollectionRow::new(format!("segment:{index}"))
                    .number("weight", f64::from(segment.weight))
                    .text("state", state_class(segment.state))
            })
            .collect(),
    );
    view.rows(
        "startup-steps",
        panel
            .steps
            .into_iter()
            .enumerate()
            .map(|(index, row)| {
                UICollectionRow::new(format!("step:{index}"))
                    .text("title", row.title)
                    .text("elapsed", row.elapsed_ms.map(duration).unwrap_or_default())
                    .text("state", state_class(row.state))
                    .text("glyph", step_glyph(row.state))
                    .flag("running", row.state == StepState::Running)
            })
            .collect(),
    );
}

/// The panel for the start of the editor opening `project`, while the
/// launcher shows it.
pub(super) fn panel(state: &LauncherState, project: &ProjectInfo, now_ms: u64) -> Option<OpeningPanel> {
    let progress = state.controller.opening(&project.path).filter(shows_opening)?;
    Some(opening_panel(
        &project.name,
        &progress,
        state.controller.last_startup(&project.path),
        now_ms,
    ))
}

fn state_class(state: StepState) -> &'static str {
    match state {
        StepState::Pending => "is-pending",
        StepState::Running => "is-running",
        StepState::Done => "is-done",
        StepState::Failed => "is-failed",
        StepState::Cancelled => "is-cancelled",
    }
}

fn step_glyph(state: StepState) -> &'static str {
    match state {
        StepState::Pending => "○",
        StepState::Running => "",
        StepState::Done => "✓",
        StepState::Failed | StepState::Cancelled => "✕",
    }
}
