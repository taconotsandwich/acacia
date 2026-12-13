use std::{
    ffi::OsString,
    fmt,
    fs::{self, File, OpenOptions},
    io::{self, IsTerminal, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Instant, SystemTime, UNIX_EPOCH},
};

use acacia_file_lock::FileLock;
use serde::Serialize;
use serde_json::{Map, Value};
use tracing::{field::Visit, span};
use tracing_subscriber::{
    EnvFilter, Registry,
    layer::{self, Layer, SubscriberExt},
    registry::LookupSpan,
};

use crate::trace_env::{TRACE_EPOCH_NS_ENV, TRACE_OUT_ENV, clear_active_trace_env_if_matches, set_active_trace_env};

static NEXT_THREAD_ID: AtomicU64 = AtomicU64::new(1);

#[cfg(test)]
#[path = "tests/trace_lifecycle.rs"]
mod lifecycle_tests;

thread_local! {
    static THREAD_NUMERIC_ID: u64 = NEXT_THREAD_ID.fetch_add(1, Ordering::Relaxed);
}

/// Configuration for initializing multi-process Chrome/Perfetto tracing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TraceConfig {
    /// Explicit trace output path (from `--trace-out`); falls back to `ACACIA_TRACE_OUT`.
    pub trace_out: Option<PathBuf>,
}

impl TraceConfig {
    /// Construct a trace configuration from an optional CLI output path.
    pub fn new(trace_out: Option<PathBuf>) -> Self {
        Self { trace_out }
    }
}

/// Active multi-process tracing session guard.
///
/// The root trace owner finalizes the shared sidecar into Chrome Trace JSON
/// (`{"traceEvents":[...]}`) on drop unless [`TraceGuard::finalize`] was called.
pub struct TraceGuard {
    shared: Arc<TraceWriterShared>,
    is_root: bool,
    finalized: bool,
}

impl TraceGuard {
    /// Shared trace writer layer if callers compose a custom subscriber.
    pub fn layer(&self) -> TraceWriterLayer {
        TraceWriterLayer {
            shared: Arc::clone(&self.shared),
        }
    }

    /// Finalize the trace immediately instead of waiting for drop.
    pub fn finalize(mut self) -> io::Result<()> {
        self.finish()
    }

    fn finish(&mut self) -> io::Result<()> {
        if self.finalized {
            return Ok(());
        }
        self.finalized = true;
        if self.is_root {
            let outcome = finalize_trace(&self.shared.output_path);
            self.shared.finalized_once.store(true, Ordering::Release);
            clear_active_trace_env_if_matches(&self.shared.output_path);
            outcome
        } else {
            Ok(())
        }
    }
}

impl Drop for TraceGuard {
    fn drop(&mut self) {
        let _ = self.finish();
    }
}

#[derive(Debug)]
struct TraceWriterShared {
    output_path: PathBuf,
    sidecar_path: PathBuf,
    lock_path: PathBuf,
    epoch_ns: u128,
    anchor_unix_ns: u128,
    anchor_instant: Instant,
    pid: u32,
    write_mutex: Mutex<()>,
    finalized_once: AtomicBool,
}

/// `tracing_subscriber::Layer` emitting Chrome/Perfetto duration (`ph: "X"`) events
/// into a shared per-trace JSONL sidecar guarded by `acacia-file-lock`.
#[derive(Clone, Debug)]
pub struct TraceWriterLayer {
    shared: Arc<TraceWriterShared>,
}

impl TraceWriterLayer {
    /// Create a trace writer layer targeting `output_path` aligned to `epoch_ns`.
    pub fn new(output_path: PathBuf, epoch_ns: u128) -> Self {
        let sidecar_path = sidecar_path_for(&output_path);
        let lock_path = lock_path_for(&output_path);
        Self {
            shared: Arc::new(TraceWriterShared {
                output_path,
                sidecar_path,
                lock_path,
                epoch_ns,
                anchor_unix_ns: current_unix_ns(),
                anchor_instant: Instant::now(),
                pid: std::process::id(),
                write_mutex: Mutex::new(()),
                finalized_once: AtomicBool::new(false),
            }),
        }
    }

    /// Final target Chrome trace file path.
    pub fn output_path(&self) -> &Path {
        &self.shared.output_path
    }
}

struct SpanTiming {
    name: &'static str,
    cat: &'static str,
    started_at: Instant,
    tid: u64,
    args: Map<String, Value>,
}

#[derive(Serialize)]
struct ChromeDurationEvent<'a> {
    name: &'a str,
    cat: &'a str,
    ph: &'static str,
    ts: f64,
    dur: f64,
    pid: u32,
    tid: u64,
    #[serde(skip_serializing_if = "Map::is_empty")]
    args: Map<String, Value>,
}

impl<S> layer::Layer<S> for TraceWriterLayer
where
    S: tracing::Subscriber + for<'a> LookupSpan<'a>,
{
    fn on_new_span(&self, attrs: &span::Attributes<'_>, id: &span::Id, ctx: layer::Context<'_, S>) {
        let Some(span) = ctx.span(id) else {
            return;
        };
        let mut args = Map::new();
        attrs.record(&mut JsonFieldVisitor(&mut args));
        let metadata = attrs.metadata();
        span.extensions_mut().insert(SpanTiming {
            name: metadata.name(),
            cat: metadata.target(),
            started_at: Instant::now(),
            tid: THREAD_NUMERIC_ID.with(|id| *id),
            args,
        });
    }

    fn on_record(&self, id: &span::Id, values: &span::Record<'_>, ctx: layer::Context<'_, S>) {
        let Some(span) = ctx.span(id) else {
            return;
        };
        let mut extensions = span.extensions_mut();
        if let Some(timing) = extensions.get_mut::<SpanTiming>() {
            values.record(&mut JsonFieldVisitor(&mut timing.args));
        }
    }

    fn on_close(&self, id: span::Id, ctx: layer::Context<'_, S>) {
        let Some(span) = ctx.span(&id) else {
            return;
        };
        let closed_at = Instant::now();
        let mut extensions = span.extensions_mut();
        let Some(timing) = extensions.remove::<SpanTiming>() else {
            return;
        };
        let anchor_offset_ns = self.shared.anchor_unix_ns.saturating_sub(self.shared.epoch_ns);
        let since_anchor_ns = timing
            .started_at
            .saturating_duration_since(self.shared.anchor_instant)
            .as_nanos();
        let ts_us = anchor_offset_ns.saturating_add(since_anchor_ns) as f64 / 1000.0;
        let dur_us = closed_at.saturating_duration_since(timing.started_at).as_nanos() as f64 / 1000.0;
        let event = ChromeDurationEvent {
            name: timing.name,
            cat: timing.cat,
            ph: "X",
            ts: ts_us,
            dur: dur_us,
            pid: self.shared.pid,
            tid: timing.tid,
            args: timing.args,
        };
        if let Ok(line) = serde_json::to_string(&event) {
            let _ = append_sidecar_line(&self.shared, &line);
        }
    }
}

/// Initialize process stderr logging and optional multi-process Chrome/Perfetto
/// tracing on a single subscriber.
///
/// The `fmt` layer writes to stderr (with ANSI styling only when stderr is a
/// terminal) under its own per-layer [`EnvFilter`] loaded from `RUST_LOG`,
/// falling back to `default_filter` when unset or blank. When
/// `config.trace_out` or `ACACIA_TRACE_OUT` is configured, a
/// [`TraceWriterLayer`] attaches unfiltered so spans record regardless of the
/// stderr filter. An optional `extra_layer` attaches to the same registry
/// unfiltered.
pub fn init_process_logging(
    config: TraceConfig,
    default_filter: &str,
    extra_layer: Option<Box<dyn Layer<Registry> + Send + Sync>>,
) -> io::Result<Option<TraceGuard>> {
    let filter = resolve_env_filter(default_filter)?;
    let (trace_layer, guard) = prepare_trace_layer(config)?;
    let fmt_layer = tracing_subscriber::fmt::layer()
        .with_writer(io::stderr)
        .with_ansi(io::stderr().is_terminal())
        .with_filter(filter);
    let subscriber = tracing_subscriber::registry()
        .with(extra_layer)
        .with(fmt_layer)
        .with(trace_layer);
    let _ = tracing::subscriber::set_global_default(subscriber);
    Ok(guard)
}

fn resolve_env_filter(default_filter: &str) -> io::Result<EnvFilter> {
    resolve_env_filter_from(default_filter, std::env::var(EnvFilter::DEFAULT_ENV).ok().as_deref())
}

pub(crate) fn resolve_env_filter_from(default_filter: &str, rust_log: Option<&str>) -> io::Result<EnvFilter> {
    let default =
        EnvFilter::try_new(default_filter).map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error))?;
    match rust_log.map(str::trim).filter(|value| !value.is_empty()) {
        Some(value) => Ok(EnvFilter::try_new(value).unwrap_or(default)),
        None => Ok(default),
    }
}

fn prepare_trace_layer(config: TraceConfig) -> io::Result<(Option<TraceWriterLayer>, Option<TraceGuard>)> {
    let raw_out = config
        .trace_out
        .or_else(|| std::env::var_os(TRACE_OUT_ENV).map(PathBuf::from))
        .filter(|path| !path.as_os_str().is_empty());
    let Some(raw_out) = raw_out else {
        return Ok((None, None));
    };
    let output_path = std::path::absolute(&raw_out)?;
    let env_out = std::env::var_os(TRACE_OUT_ENV)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .and_then(|path| std::path::absolute(&path).ok());
    let env_epoch = std::env::var(TRACE_EPOCH_NS_ENV)
        .ok()
        .and_then(|raw| raw.parse::<u128>().ok());

    let (is_root, epoch_ns) = match (env_out.as_ref(), env_epoch) {
        (Some(parent_out), Some(parent_epoch)) if parent_out == &output_path => (false, parent_epoch),
        _ => (true, current_unix_ns()),
    };

    if is_root {
        prepare_root_sidecar(&output_path)?;
    }
    set_active_trace_env(output_path.clone(), epoch_ns);

    let layer = TraceWriterLayer::new(output_path, epoch_ns);
    let shared = Arc::clone(&layer.shared);
    Ok((
        Some(layer),
        Some(TraceGuard {
            shared,
            is_root,
            finalized: false,
        }),
    ))
}

/// Merge all JSONL sidecar duration events for `path` into valid Chrome Trace JSON
/// (`{"traceEvents":[...]}`) atomically under `acacia-file-lock`.
pub fn finalize_trace(path: &Path) -> io::Result<()> {
    let output_path = std::path::absolute(path)?;
    let sidecar_path = sidecar_path_for(&output_path);
    let lock_path = lock_path_for(&output_path);
    if let Some(parent) = output_path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }

    let final_bytes = {
        let _lock = acquire_trace_lock(&lock_path)?;
        if !sidecar_path.exists() && output_path.exists() {
            return Ok(());
        }
        let raw = match fs::read_to_string(&sidecar_path) {
            Ok(content) => content,
            Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
            Err(error) => return Err(error),
        };
        let mut events = Vec::new();
        for line in raw.lines().filter(|line| !line.trim().is_empty()) {
            let value: Value =
                serde_json::from_str(line).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
            events.push(value);
        }
        events.sort_by(|left, right| {
            let left_ts = left.get("ts").and_then(Value::as_f64).unwrap_or(0.0);
            let right_ts = right.get("ts").and_then(Value::as_f64).unwrap_or(0.0);
            left_ts.total_cmp(&right_ts)
        });
        let temp_path = temp_path_for(&output_path);
        let document = serde_json::json!({ "traceEvents": events });
        let bytes = serde_json::to_vec(&document).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        fs::write(&temp_path, &bytes)?;
        fs::rename(&temp_path, &output_path)?;
        let _ = fs::remove_file(&sidecar_path);
        bytes.len()
    };
    let _ = final_bytes;
    let _ = fs::remove_file(&lock_path);
    Ok(())
}

fn prepare_root_sidecar(output_path: &Path) -> io::Result<()> {
    if let Some(parent) = output_path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    let lock_path = lock_path_for(output_path);
    let sidecar_path = sidecar_path_for(output_path);
    let _lock = acquire_trace_lock(&lock_path)?;
    File::create(&sidecar_path)?;
    Ok(())
}

fn append_sidecar_line(shared: &TraceWriterShared, line: &str) -> io::Result<()> {
    if shared.finalized_once.load(Ordering::Acquire) {
        return Ok(());
    }
    if let Some(parent) = shared.sidecar_path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    let _in_process = shared
        .write_mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let _file_lock = acquire_trace_lock(&shared.lock_path)?;
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&shared.sidecar_path)?;
    file.write_all(line.as_bytes())?;
    file.write_all(b"\n")?;
    file.flush()?;
    Ok(())
}

fn acquire_trace_lock(lock_path: &Path) -> io::Result<FileLock> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(lock_path)?;
    FileLock::lock(file)
}

fn sidecar_path_for(output_path: &Path) -> PathBuf {
    append_suffix(output_path, ".events.jsonl")
}

fn lock_path_for(output_path: &Path) -> PathBuf {
    append_suffix(output_path, ".trace.lock")
}

fn temp_path_for(output_path: &Path) -> PathBuf {
    append_suffix(output_path, &format!(".tmp.{}", std::process::id()))
}

fn append_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut raw: OsString = path.as_os_str().to_os_string();
    raw.push(suffix);
    PathBuf::from(raw)
}

fn current_unix_ns() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos()
}

struct JsonFieldVisitor<'a>(&'a mut Map<String, Value>);

impl Visit for JsonFieldVisitor<'_> {
    fn record_f64(&mut self, field: &tracing::field::Field, value: f64) {
        if let Some(number) = serde_json::Number::from_f64(value) {
            self.0.insert(field.name().to_owned(), Value::Number(number));
        }
    }

    fn record_i64(&mut self, field: &tracing::field::Field, value: i64) {
        self.0.insert(field.name().to_owned(), Value::from(value));
    }

    fn record_u64(&mut self, field: &tracing::field::Field, value: u64) {
        self.0.insert(field.name().to_owned(), Value::from(value));
    }

    fn record_bool(&mut self, field: &tracing::field::Field, value: bool) {
        self.0.insert(field.name().to_owned(), Value::Bool(value));
    }

    fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
        self.0.insert(field.name().to_owned(), Value::String(value.to_owned()));
    }

    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn fmt::Debug) {
        self.0
            .insert(field.name().to_owned(), Value::String(format!("{value:?}")));
    }
}
