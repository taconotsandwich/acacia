use std::sync::atomic::{AtomicBool, Ordering};

static ENABLED: AtomicBool = AtomicBool::new(false);

/// Enable Tracy events for this process. The profiler plugin follows its config.
/// Existing scopes still finish when reporting is disabled mid-scope.
pub fn set_enabled(enabled: bool) {
    ENABLED.store(enabled, Ordering::Relaxed);
}

/// Whether Acacia is currently reporting to Tracy.
pub fn is_enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

/// Mark the live frame boundary, independently of delayed GPU result delivery.
pub fn frame_mark() {
    if is_enabled() {
        tracy_client::Client::start().frame_mark();
    }
}

/// A live Tracy scope without retaining a second copy in Acacia's span buffer.
pub struct TracyScope {
    _span: Option<tracy_client::Span>,
}

#[track_caller]
pub fn scope(name: &str) -> TracyScope {
    TracyScope { _span: begin(name) }
}

#[track_caller]
pub(crate) fn begin(name: &str) -> Option<tracy_client::Span> {
    if !is_enabled() {
        return None;
    }
    let location = std::panic::Location::caller();
    Some(tracy_client::Client::start().span_alloc(
        Some(name),
        "",
        location.file(),
        location.line(),
        0,
    ))
}
