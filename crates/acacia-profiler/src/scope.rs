use std::cell::RefCell;
#[cfg(not(target_arch = "wasm32"))]
use std::time::Instant;
#[cfg(target_arch = "wasm32")]
use web_time::Instant;

use crate::data::SpanRecord;

thread_local! {
    static SPAN_STACK: RefCell<Vec<SpanEntry>> = const { RefCell::new(Vec::new()) };
    static COMPLETED_SPANS: RefCell<Vec<BufferedSpan>> = const { RefCell::new(Vec::new()) };
    static FRAME_ORIGIN: RefCell<Option<Instant>> = const { RefCell::new(None) };
}

struct SpanEntry {
    name: SpanName,
    start: Instant,
    depth: u32,
    #[cfg(feature = "profiler-tracy")]
    tracy: Option<tracy_client::Span>,
}

enum SpanName {
    Owned(String),
    Static(&'static str),
    Counter(&'static str, u64),
}

struct BufferedSpan {
    name: SpanName,
    start_us: f64,
    duration_us: f64,
    depth: u32,
    thread_id: u64,
}

/// Provision this thread's capture storage during setup. Collection retains it.
pub fn reserve(max_depth: usize, pending_records: usize) {
    SPAN_STACK.with(|stack| stack.borrow_mut().reserve(max_depth));
    COMPLETED_SPANS.with(|spans| spans.borrow_mut().reserve(pending_records));
}

/// Record a numeric sample without formatting its name during application work.
/// Legacy trace consumers receive the name/value string when spans are collected.
pub fn counter(name: &'static str, value: u64) {
    let start_us = FRAME_ORIGIN.with(|f| {
        f.borrow()
            .map(|origin| origin.elapsed().as_secs_f64() * 1_000_000.0)
            .unwrap_or(0.0)
    });
    let depth = SPAN_STACK.with(|stack| stack.borrow().len() as u32);
    COMPLETED_SPANS.with(|spans| {
        spans.borrow_mut().push(BufferedSpan {
            name: SpanName::Counter(name, value),
            start_us,
            duration_us: 0.0,
            depth,
            thread_id: thread_id(),
        })
    });
}

/// Set the frame origin timestamp. Call at the start of each frame.
pub fn set_frame_origin(origin: Instant) {
    FRAME_ORIGIN.with(|f| *f.borrow_mut() = Some(origin));
}

/// The current thread's frame origin, for a worker that records spans on
/// this thread's behalf.
pub fn frame_origin() -> Option<Instant> {
    FRAME_ORIGIN.with(|f| *f.borrow())
}

/// Add spans another thread recorded on this thread's behalf, so the next
/// [`take_spans`] here returns them.
pub fn append_spans(spans: Vec<SpanRecord>) {
    COMPLETED_SPANS.with(|completed| {
        completed
            .borrow_mut()
            .extend(spans.into_iter().map(|span| BufferedSpan {
                name: SpanName::Owned(span.name),
                start_us: span.start_us,
                duration_us: span.duration_us,
                depth: span.depth,
                thread_id: span.thread_id,
            }))
    });
}

/// Begin a named profiling scope. Returns a depth for validation.
#[track_caller]
pub fn begin(name: &str) -> u32 {
    begin_at(name, Instant::now())
}

#[track_caller]
fn begin_at(name: &str, started: Instant) -> u32 {
    begin_named(name, SpanName::Owned(name.to_owned()), started)
}

#[track_caller]
fn begin_named(name: &str, stored: SpanName, started: Instant) -> u32 {
    #[cfg(not(feature = "profiler-tracy"))]
    let _ = name;
    #[cfg(feature = "profiler-tracy")]
    let tracy = crate::tracy::begin(name);
    SPAN_STACK.with(|stack| {
        let mut stack = stack.borrow_mut();
        let depth = stack.len() as u32;
        stack.push(SpanEntry {
            name: stored,
            start: started,
            depth,
            #[cfg(feature = "profiler-tracy")]
            tracy,
        });
        depth
    })
}

/// End the most recent profiling scope.
pub fn end() {
    end_at(Instant::now());
}

fn end_at(completed: Instant) {
    SPAN_STACK.with(|stack| {
        let entry = {
            let mut stack = stack.borrow_mut();
            stack.pop()
        };

        if let Some(entry) = entry {
            let elapsed = completed.duration_since(entry.start);
            #[cfg(feature = "profiler-tracy")]
            drop(entry.tracy);
            let start_us = FRAME_ORIGIN.with(|f| {
                f.borrow()
                    .map(|origin| entry.start.duration_since(origin).as_secs_f64() * 1_000_000.0)
                    .unwrap_or(0.0)
            });

            let span = BufferedSpan {
                name: entry.name,
                start_us,
                duration_us: elapsed.as_secs_f64() * 1_000_000.0,
                depth: entry.depth,
                thread_id: thread_id(),
            };

            COMPLETED_SPANS.with(|spans| {
                spans.borrow_mut().push(span);
            });
        }
    });
}

/// Take all completed spans for the current thread. Clears the buffer.
pub fn take_spans() -> Vec<SpanRecord> {
    COMPLETED_SPANS.with(|spans| {
        spans
            .borrow_mut()
            .drain(..)
            .map(|span| SpanRecord {
                name: match span.name {
                    SpanName::Owned(name) => name,
                    SpanName::Static(name) => name.to_owned(),
                    SpanName::Counter(name, value) => format!("{name}={value}"),
                },
                start_us: span.start_us,
                duration_us: span.duration_us,
                depth: span.depth,
                thread_id: span.thread_id,
            })
            .collect()
    })
}

/// RAII guard that calls `end()` on drop.
pub struct ScopeGuard {
    _thread: std::marker::PhantomData<*mut ()>,
}

impl ScopeGuard {
    /// Capture a static scope name without copying it into heap storage.
    #[track_caller]
    pub fn new_static(name: &'static str) -> Self {
        begin_named(name, SpanName::Static(name), Instant::now());
        Self {
            _thread: std::marker::PhantomData,
        }
    }

    #[track_caller]
    pub fn new(name: &str) -> Self {
        begin(name);
        Self {
            _thread: std::marker::PhantomData,
        }
    }
}

impl Drop for ScopeGuard {
    fn drop(&mut self) {
        end();
    }
}

/// Convenience macro for scoped profiling.
/// Usage: `scope!("my_function")` creates a ScopeGuard that times until end of scope.
#[macro_export]
macro_rules! scope {
    ($name:expr) => {
        let _scope_guard = $crate::scope::ScopeGuard::new($name);
    };
}

fn thread_id() -> u64 {
    use std::hash::{Hash, Hasher};
    let id = std::thread::current().id();
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    id.hash(&mut hasher);
    hasher.finish()
}

#[cfg(test)]
#[path = "tests/scope/mod.rs"]
mod tests;
