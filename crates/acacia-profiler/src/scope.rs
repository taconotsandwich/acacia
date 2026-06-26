use std::cell::RefCell;
use std::time::Instant;

use crate::data::SpanRecord;

thread_local! {
    static SPAN_STACK: RefCell<Vec<SpanEntry>> = const { RefCell::new(Vec::new()) };
    static COMPLETED_SPANS: RefCell<Vec<SpanRecord>> = const { RefCell::new(Vec::new()) };
    static FRAME_ORIGIN: RefCell<Option<Instant>> = const { RefCell::new(None) };
}

struct SpanEntry {
    name: String,
    start: Instant,
    depth: u32,
}

fn drain_vec_preserving_capacity<T>(source: &mut Vec<T>) -> Vec<T> {
    let mut drained = Vec::with_capacity(source.len());
    drained.extend(source.drain(..));
    drained
}

/// Set the frame origin timestamp. Call at the start of each frame.
pub fn set_frame_origin(origin: Instant) {
    FRAME_ORIGIN.with(|f| *f.borrow_mut() = Some(origin));
}

/// Begin a named profiling scope. Returns a depth for validation.
pub fn begin(name: &str) -> u32 {
    SPAN_STACK.with(|stack| {
        let mut stack = stack.borrow_mut();
        let depth = stack.len() as u32;
        stack.push(SpanEntry {
            name: name.to_string(),
            start: Instant::now(),
            depth,
        });
        depth
    })
}

/// End the most recent profiling scope.
pub fn end() {
    SPAN_STACK.with(|stack| {
        let entry = {
            let mut stack = stack.borrow_mut();
            stack.pop()
        };

        if let Some(entry) = entry {
            let elapsed = entry.start.elapsed();
            let start_us = FRAME_ORIGIN.with(|f| {
                f.borrow()
                    .map(|origin| entry.start.duration_since(origin).as_secs_f64() * 1_000_000.0)
                    .unwrap_or(0.0)
            });

            let span = SpanRecord {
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
    COMPLETED_SPANS.with(|spans| drain_vec_preserving_capacity(&mut spans.borrow_mut()))
}

/// RAII guard that calls `end()` on drop.
pub struct ScopeGuard {
    _private: (),
}

impl ScopeGuard {
    pub fn new(name: &str) -> Self {
        begin(name);
        Self { _private: () }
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
mod tests {
    use super::*;

    #[test]
    fn begin_end_produces_span() {
        set_frame_origin(Instant::now());
        begin("test_span");
        std::thread::sleep(std::time::Duration::from_micros(100));
        end();

        let spans = take_spans();
        assert_eq!(spans.len(), 1);
        assert_eq!(spans[0].name, "test_span");
        assert!(spans[0].duration_us > 0.0);
        assert_eq!(spans[0].depth, 0);
    }

    #[test]
    fn nested_scopes() {
        set_frame_origin(Instant::now());
        begin("outer");
        begin("inner");
        end();
        end();

        let spans = take_spans();
        assert_eq!(spans.len(), 2);
        assert_eq!(spans[0].name, "inner");
        assert_eq!(spans[0].depth, 1);
        assert_eq!(spans[1].name, "outer");
        assert_eq!(spans[1].depth, 0);
    }

    #[test]
    fn scope_guard_drop() {
        set_frame_origin(Instant::now());
        {
            let _guard = ScopeGuard::new("guarded");
        }

        let spans = take_spans();
        assert_eq!(spans.len(), 1);
        assert_eq!(spans[0].name, "guarded");
    }

    #[test]
    fn take_spans_clears() {
        set_frame_origin(Instant::now());
        begin("a");
        end();

        let spans1 = take_spans();
        assert_eq!(spans1.len(), 1);

        let spans2 = take_spans();
        assert!(spans2.is_empty());
    }

    #[test]
    fn take_spans_preserves_completed_buffer_capacity() {
        COMPLETED_SPANS.with(|spans| spans.borrow_mut().reserve(4));
        let capacity = COMPLETED_SPANS.with(|spans| spans.borrow().capacity());

        set_frame_origin(Instant::now());
        begin("capacity");
        end();
        let spans = take_spans();

        assert_eq!(spans.len(), 1);
        COMPLETED_SPANS.with(|completed| {
            let completed = completed.borrow();
            assert!(completed.is_empty());
            assert_eq!(completed.capacity(), capacity);
        });
    }

    #[test]
    fn imbalanced_end_no_panic() {
        end();
        let spans = take_spans();
        assert!(spans.is_empty());
    }
}
