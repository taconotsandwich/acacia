use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(not(target_arch = "wasm32"))]
use std::time::Instant;
#[cfg(target_arch = "wasm32")]
use web_time::Instant;

use crate::data::{CounterRecord, GaugeRecord, SpanRecord};

/// Maximum completed spans retained per frame per collection thread before drops are counted.
pub const MAX_SPANS_PER_FRAME: usize = 16_384;

const MAX_INTERNED_SYMBOLS: usize = 16_384;

static ENABLED: AtomicBool = AtomicBool::new(false);

/// Interned identifier for a scope, counter, or gauge name on the current thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SymbolId(pub u32);

/// Combined per-thread profiler samples drained at frame boundaries or worker join.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ThreadFrameSamples {
    pub spans: Vec<SpanRecord>,
    pub dropped_spans: u32,
    pub counters: Vec<CounterRecord>,
    pub gauges: Vec<GaugeRecord>,
}

thread_local! {
    static THREAD_STATE: RefCell<ThreadProfilerState> = RefCell::new(ThreadProfilerState::default());
}

#[derive(Default)]
struct SymbolTable {
    entries: Vec<Cow<'static, str>>,
    by_name: HashMap<Cow<'static, str>, SymbolId>,
}

impl SymbolTable {
    fn intern_static(&mut self, name: &'static str) -> Option<SymbolId> {
        if let Some(&id) = self.by_name.get(name) {
            return Some(id);
        }
        if self.entries.len() >= MAX_INTERNED_SYMBOLS {
            return None;
        }
        let id = SymbolId(self.entries.len() as u32);
        let cow = Cow::Borrowed(name);
        self.entries.push(cow.clone());
        self.by_name.insert(cow, id);
        Some(id)
    }

    fn intern(&mut self, name: &str) -> Option<SymbolId> {
        if let Some(&id) = self.by_name.get(name) {
            return Some(id);
        }
        if self.entries.len() >= MAX_INTERNED_SYMBOLS {
            return None;
        }
        let id = SymbolId(self.entries.len() as u32);
        let cow: Cow<'static, str> = Cow::Owned(name.to_owned());
        self.entries.push(cow.clone());
        self.by_name.insert(cow, id);
        Some(id)
    }

    fn resolve(&self, id: SymbolId) -> &str {
        self.entries
            .get(id.0 as usize)
            .map(|entry| entry.as_ref())
            .unwrap_or("")
    }

    fn clear(&mut self) {
        self.entries.clear();
        self.by_name.clear();
    }
}

enum SpanName {
    Symbol(SymbolId),
    Overflow(String),
}

impl SpanName {
    fn from_static(table: &mut SymbolTable, name: &'static str) -> Self {
        match table.intern_static(name) {
            Some(id) => Self::Symbol(id),
            None => Self::Overflow(name.to_owned()),
        }
    }

    fn from_str(table: &mut SymbolTable, name: &str) -> Self {
        match table.intern(name) {
            Some(id) => Self::Symbol(id),
            None => Self::Overflow(name.to_owned()),
        }
    }

    fn into_string(self, table: &SymbolTable) -> String {
        match self {
            Self::Symbol(id) => table.resolve(id).to_owned(),
            Self::Overflow(name) => name,
        }
    }
}

struct SpanEntry {
    name: SpanName,
    start: Instant,
    depth: u32,
    #[cfg(feature = "profiler-tracy")]
    tracy: Option<tracy_client::Span>,
}

struct BufferedSpan {
    name: SpanName,
    start_us: f64,
    duration_us: f64,
    depth: u32,
    thread_id: u64,
}

#[derive(Default)]
struct ThreadProfilerState {
    interner: SymbolTable,
    span_stack: Vec<SpanEntry>,
    completed_spans: Vec<BufferedSpan>,
    dropped_spans: u32,
    counters: HashMap<SymbolId, i64>,
    gauges: HashMap<SymbolId, f64>,
    frame_origin: Option<Instant>,
}

impl ThreadProfilerState {
    fn reset(&mut self) {
        self.span_stack.clear();
        self.completed_spans.clear();
        self.dropped_spans = 0;
        self.counters.clear();
        self.gauges.clear();
        self.frame_origin = None;
        self.interner.clear();
    }

    fn record_span(&mut self, span: BufferedSpan) {
        if self.completed_spans.len() < MAX_SPANS_PER_FRAME {
            self.completed_spans.push(span);
        } else {
            self.dropped_spans = self.dropped_spans.saturating_add(1);
        }
    }

    fn take_spans(&mut self) -> Vec<SpanRecord> {
        let interner = &self.interner;
        self.completed_spans
            .drain(..)
            .map(|span| SpanRecord {
                name: span.name.into_string(interner),
                start_us: span.start_us,
                duration_us: span.duration_us,
                depth: span.depth,
                thread_id: span.thread_id,
            })
            .collect()
    }

    fn take_counters(&mut self) -> Vec<CounterRecord> {
        let interner = &self.interner;
        let mut records: Vec<CounterRecord> = self
            .counters
            .drain()
            .map(|(id, value)| CounterRecord {
                name: interner.resolve(id).to_owned(),
                value,
            })
            .collect();
        records.sort_by(|a, b| a.name.cmp(&b.name));
        records
    }

    fn take_gauges(&mut self) -> Vec<GaugeRecord> {
        let interner = &self.interner;
        let mut records: Vec<GaugeRecord> = self
            .gauges
            .drain()
            .map(|(id, value)| GaugeRecord {
                name: interner.resolve(id).to_owned(),
                value,
            })
            .collect();
        records.sort_by(|a, b| a.name.cmp(&b.name));
        records
    }

    fn take_dropped_spans(&mut self) -> u32 {
        std::mem::take(&mut self.dropped_spans)
    }
}

/// Enable or disable thread-local scope/counter/gauge recording process-wide.
///
/// Disabling clears the calling thread's active stack, buffered samples, and intern table.
pub fn set_enabled(enabled: bool) {
    ENABLED.store(enabled, Ordering::Release);
    if !enabled {
        reset_thread_state();
    }
}

/// Return whether scope/counter/gauge recording is currently enabled.
pub fn is_enabled() -> bool {
    ENABLED.load(Ordering::Acquire)
}

/// Clear all active spans, completed samples, counters, gauges, and interned names on this thread.
pub fn reset_thread_state() {
    THREAD_STATE.with(|state| state.borrow_mut().reset());
}

/// Preallocate the current thread's span buffers so profiling scopes execute without heap growth.
pub fn reserve(max_depth: usize, pending_records: usize) {
    THREAD_STATE.with(|state| {
        let mut state = state.borrow_mut();
        state.span_stack.reserve(max_depth);
        state.completed_spans.reserve(pending_records);
    });
}

/// Record a signed delta counter sample on the current thread (summed per frame).
pub fn counter(name: &str, delta: i64) {
    if !is_enabled() {
        return;
    }
    THREAD_STATE.with(|state| {
        let mut state = state.borrow_mut();
        if let Some(id) = state.interner.intern(name) {
            let entry = state.counters.entry(id).or_insert(0);
            *entry = entry.saturating_add(delta);
        }
    });
}

/// Record a signed delta counter sample with a static name on the current thread.
pub fn counter_static(name: &'static str, delta: i64) {
    if !is_enabled() {
        return;
    }
    THREAD_STATE.with(|state| {
        let mut state = state.borrow_mut();
        if let Some(id) = state.interner.intern_static(name) {
            let entry = state.counters.entry(id).or_insert(0);
            *entry = entry.saturating_add(delta);
        }
    });
}

/// Record a last-write-wins finite gauge sample on the current thread.
pub fn gauge(name: &str, value: f64) {
    if !is_enabled() || !value.is_finite() {
        return;
    }
    THREAD_STATE.with(|state| {
        let mut state = state.borrow_mut();
        if let Some(id) = state.interner.intern(name) {
            state.gauges.insert(id, value);
        }
    });
}

/// Record a last-write-wins finite gauge sample with a static name on the current thread.
pub fn gauge_static(name: &'static str, value: f64) {
    if !is_enabled() || !value.is_finite() {
        return;
    }
    THREAD_STATE.with(|state| {
        let mut state = state.borrow_mut();
        if let Some(id) = state.interner.intern_static(name) {
            state.gauges.insert(id, value);
        }
    });
}

/// Set the frame start instant so subsequent spans record frame-relative `start_us`.
pub fn set_frame_origin(origin: Instant) {
    THREAD_STATE.with(|state| state.borrow_mut().frame_origin = Some(origin));
}

/// The current thread's frame origin, for a worker that records spans on this thread's behalf.
pub fn frame_origin() -> Option<Instant> {
    THREAD_STATE.with(|state| state.borrow().frame_origin)
}

/// Add spans another thread recorded on this thread's behalf, honoring [`MAX_SPANS_PER_FRAME`].
pub fn append_spans(spans: Vec<SpanRecord>) {
    if !is_enabled() || spans.is_empty() {
        return;
    }
    THREAD_STATE.with(|state| {
        let mut state = state.borrow_mut();
        for span in spans {
            let name = SpanName::from_str(&mut state.interner, &span.name);
            state.record_span(BufferedSpan {
                name,
                start_us: span.start_us,
                duration_us: span.duration_us,
                depth: span.depth,
                thread_id: span.thread_id,
            });
        }
    });
}

/// Add dropped span counts accumulated on worker threads onto this thread's count.
pub fn append_dropped_spans(dropped: u32) {
    if !is_enabled() || dropped == 0 {
        return;
    }
    THREAD_STATE.with(|state| {
        let mut state = state.borrow_mut();
        state.dropped_spans = state.dropped_spans.saturating_add(dropped);
    });
}

/// Merge worker counter records into the current thread's frame counters (summing values).
pub fn append_counters(counters: &[CounterRecord]) {
    if !is_enabled() || counters.is_empty() {
        return;
    }
    THREAD_STATE.with(|state| {
        let mut state = state.borrow_mut();
        for counter in counters {
            if let Some(id) = state.interner.intern(&counter.name) {
                let entry = state.counters.entry(id).or_insert(0);
                *entry = entry.saturating_add(counter.value);
            }
        }
    });
}

/// Merge worker gauge records into the current thread's frame gauges (last-write-wins finite).
pub fn append_gauges(gauges: &[GaugeRecord]) {
    if !is_enabled() || gauges.is_empty() {
        return;
    }
    THREAD_STATE.with(|state| {
        let mut state = state.borrow_mut();
        for gauge in gauges {
            if gauge.value.is_finite()
                && let Some(id) = state.interner.intern(&gauge.name)
            {
                state.gauges.insert(id, gauge.value);
            }
        }
    });
}

/// Merge all spans, dropped counts, counters, and gauges from a worker onto this thread.
pub fn append_thread_samples(samples: ThreadFrameSamples) {
    if !is_enabled() {
        return;
    }
    append_spans(samples.spans);
    append_dropped_spans(samples.dropped_spans);
    append_counters(&samples.counters);
    append_gauges(&samples.gauges);
}

/// Begin a named profiling scope. Must be paired with [`end`]. Returns the nesting depth.
pub fn begin(name: &str) -> u32 {
    if !is_enabled() {
        return 0;
    }
    let started = Instant::now();
    #[cfg(feature = "profiler-tracy")]
    let tracy = crate::tracy::begin(name);
    THREAD_STATE.with(|state| {
        let mut state = state.borrow_mut();
        let stored = SpanName::from_str(&mut state.interner, name);
        let depth = state.span_stack.len() as u32;
        state.span_stack.push(SpanEntry {
            name: stored,
            start: started,
            depth,
            #[cfg(feature = "profiler-tracy")]
            tracy,
        });
        depth
    })
}

/// Begin a profiling scope using a static string name. Returns the nesting depth.
pub fn begin_static(name: &'static str) -> u32 {
    if !is_enabled() {
        return 0;
    }
    let started = Instant::now();
    #[cfg(feature = "profiler-tracy")]
    let tracy = crate::tracy::begin(name);
    THREAD_STATE.with(|state| {
        let mut state = state.borrow_mut();
        let stored = SpanName::from_static(&mut state.interner, name);
        let depth = state.span_stack.len() as u32;
        state.span_stack.push(SpanEntry {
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
    if !is_enabled() {
        return;
    }
    let completed = Instant::now();
    let tid = thread_id();
    THREAD_STATE.with(|state| {
        let mut state = state.borrow_mut();
        let Some(entry) = state.span_stack.pop() else {
            return;
        };
        let elapsed = completed.duration_since(entry.start);
        #[cfg(feature = "profiler-tracy")]
        drop(entry.tracy);
        let start_us = state
            .frame_origin
            .map(|origin| entry.start.saturating_duration_since(origin).as_secs_f64() * 1_000_000.0)
            .unwrap_or(0.0);
        state.record_span(BufferedSpan {
            name: entry.name,
            start_us,
            duration_us: elapsed.as_secs_f64() * 1_000_000.0,
            depth: entry.depth,
            thread_id: tid,
        });
    });
}

/// Drain all completed spans recorded on the current thread.
pub fn take_spans() -> Vec<SpanRecord> {
    THREAD_STATE.with(|state| state.borrow_mut().take_spans())
}

/// Drain the dropped span count on the current thread.
pub fn take_dropped_spans() -> u32 {
    THREAD_STATE.with(|state| state.borrow_mut().take_dropped_spans())
}

/// Drain all counter samples recorded on the current thread, sorted by name.
pub fn take_counters() -> Vec<CounterRecord> {
    THREAD_STATE.with(|state| state.borrow_mut().take_counters())
}

/// Drain all gauge samples recorded on the current thread, sorted by name.
pub fn take_gauges() -> Vec<GaugeRecord> {
    THREAD_STATE.with(|state| state.borrow_mut().take_gauges())
}

/// Drain all spans, dropped span count, counters, and gauges on the current thread.
pub fn take_thread_samples() -> ThreadFrameSamples {
    THREAD_STATE.with(|state| {
        let mut state = state.borrow_mut();
        ThreadFrameSamples {
            spans: state.take_spans(),
            dropped_spans: state.take_dropped_spans(),
            counters: state.take_counters(),
            gauges: state.take_gauges(),
        }
    })
}

/// RAII scope guard that ends its span on drop.
pub struct ScopeGuard {
    active: bool,
    _thread: std::marker::PhantomData<*mut ()>,
}

impl ScopeGuard {
    /// Capture a static scope name without copying string storage on creation.
    #[track_caller]
    pub fn new_static(name: &'static str) -> Self {
        if !is_enabled() {
            return Self {
                active: false,
                _thread: std::marker::PhantomData,
            };
        }
        begin_static(name);
        Self {
            active: true,
            _thread: std::marker::PhantomData,
        }
    }

    #[track_caller]
    pub fn new(name: &str) -> Self {
        if !is_enabled() {
            return Self {
                active: false,
                _thread: std::marker::PhantomData,
            };
        }
        begin(name);
        Self {
            active: true,
            _thread: std::marker::PhantomData,
        }
    }
}

impl Drop for ScopeGuard {
    fn drop(&mut self) {
        if self.active {
            end();
        }
    }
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
