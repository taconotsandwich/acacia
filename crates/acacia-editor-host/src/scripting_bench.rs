//! Benchmark and test accessors for internal editor scripting hot paths.
//!
//! Kept behind `#[cfg(any(test, feature = "benchmarks"))]` so default-feature
//! builds expose no benchmark-only surface.

use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::Instant;

use acacia_core::Entity;

use crate::editor_services::{EditorServices, ExtensionServiceError};
use crate::managed_editor::EditorCodeTick;
use crate::presentation::PresentationEndpoint;

/// Outcome of one C# editor code tick (`EditorServices::tick_editor_code`).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct EditorCodeTickSummary {
    pub ran: bool,
    pub updates_subscribed: bool,
    pub work_due: bool,
}

impl From<EditorCodeTick> for EditorCodeTickSummary {
    fn from(tick: EditorCodeTick) -> Self {
        Self {
            ran: tick.ran,
            updates_subscribed: tick.updates_subscribed,
            work_due: tick.work_due,
        }
    }
}

/// Run one host tick of loaded C# editor code (`EditorServices::tick_editor_code`).
pub fn tick_editor_code(services: &Rc<EditorServices>) -> (bool, EditorCodeTickSummary) {
    let (changed, tick) = services.tick_editor_code();
    (changed, tick.into())
}

/// Fetch provider window snapshots and reconcile managed dock panels
/// (`EditorServices::refresh_managed_windows`).
pub fn refresh_managed_windows(services: &Rc<EditorServices>) -> Result<(), ExtensionServiceError> {
    services.refresh_managed_windows()
}

/// Present mounted extension window canvases and refresh managed window state
/// (`EditorServices::present_extension_windows`).
pub fn present_extension_windows(
    services: &Rc<EditorServices>,
    canvases: &BTreeMap<String, Entity>,
) -> Result<(), ExtensionServiceError> {
    services.present_extension_windows(canvases)
}

/// Run one interval check of visible extension windows at `now`
/// (`EditorServices::update_extension_windows`).
pub fn update_extension_windows(services: &Rc<EditorServices>, now: Instant) -> bool {
    services.update_extension_windows(now)
}

/// Whether `services` keeps the session thread ticking without an external wake
/// (`EditorServices::has_pending_work`).
pub fn has_pending_work(services: &EditorServices) -> bool {
    services.has_pending_work()
}

/// Replace the presentation endpoint held by `services` for benchmark harnesses
/// that drive mounted UI canvases directly.
pub fn set_presentation_endpoint(services: &EditorServices, endpoint: Option<Rc<dyn PresentationEndpoint>>) {
    services.presentation().set_endpoint(endpoint);
}

#[cfg(test)]
#[path = "tests/scripting_bench.rs"]
mod tests;
