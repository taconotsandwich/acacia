//! A `tracing` subscriber layer that captures log events and forwards them
//! to the console's `LogCollectorSender`. This bridges Rust `tracing` logs
//! (including from third-party crates like wgpu, naga, etc.) into the
//! console pipeline.

use tracing::Event;
use tracing_subscriber::layer;

use crate::collector::LogCollectorSender;
use crate::entry::{LogEntry, LogLevel, LogSource};

mod subscriptions;
pub use subscriptions::{ConsoleLogSubscription, ConsoleLogSubscriptions};

enum Destination {
    Collector(LogCollectorSender),
    Subscriptions(ConsoleLogSubscriptions),
}

/// A `tracing_subscriber::Layer` that sends log events to the console collector.
pub struct ConsoleTracingLayer {
    destination: Destination,
}

impl ConsoleTracingLayer {
    pub fn new(sender: LogCollectorSender) -> Self {
        Self {
            destination: Destination::Collector(sender),
        }
    }

    pub fn subscribed(subscriptions: ConsoleLogSubscriptions) -> Self {
        Self {
            destination: Destination::Subscriptions(subscriptions),
        }
    }
}

impl<S> layer::Layer<S> for ConsoleTracingLayer
where
    S: tracing::Subscriber,
{
    fn on_event(&self, event: &Event<'_>, _ctx: layer::Context<'_, S>) {
        let metadata = event.metadata();

        let mut text = EntryText::default();
        event.record(&mut text);
        let message = text.into_message();

        if !should_capture(*metadata.level(), metadata.target(), &message) {
            return;
        }

        let level = match *metadata.level() {
            tracing::Level::ERROR => LogLevel::Error,
            tracing::Level::WARN => LogLevel::Warning,
            tracing::Level::INFO => LogLevel::Log,
            tracing::Level::DEBUG => LogLevel::Verbose,
            tracing::Level::TRACE => LogLevel::Verbose,
        };

        let source = LogSource::Rust {
            module: metadata.module_path().unwrap_or("").to_string(),
            file: metadata.file().unwrap_or("").to_string(),
            line: metadata.line().unwrap_or(0),
        };

        // Capture a stack trace for Error/Assert level entries when
        // RUST_BACKTRACE is enabled.
        let stack_trace = if matches!(level, LogLevel::Error | LogLevel::Assert) {
            let bt = std::backtrace::Backtrace::capture();
            match bt.status() {
                std::backtrace::BacktraceStatus::Captured => Some(bt.to_string()),
                _ => None,
            }
        } else {
            None
        };

        let entry = LogEntry {
            id: 0,
            timestamp_ms: 0.0,
            frame_number: None,
            level,
            category: metadata.target().into(),
            message: message.into(),
            source,
            stack_trace,
            context_entity: None,
        };

        match &self.destination {
            Destination::Collector(sender) => sender.send(entry),
            Destination::Subscriptions(subscriptions) => subscriptions.send(entry),
        }
    }
}

fn should_capture(level: tracing::Level, target: &str, message: &str) -> bool {
    match level {
        tracing::Level::ERROR => true,
        // wgpu always installs a VK_EXT_debug_utils messenger and forwards the
        // Vulkan loader's own informational/object-enumeration lines as WARN,
        // independent of whether validation layers are enabled. That's driver
        // chatter, not an actionable application warning, so it never reaches
        // the user-facing log; a genuine WARN from any target (including
        // third-party ones like wgpu_core) still passes.
        tracing::Level::WARN => !is_vulkan_loader_noise(message),
        tracing::Level::INFO | tracing::Level::DEBUG => is_first_party_target(target),
        // TRACE is reserved for per-frame diagnostics; never surface it on the
        // editor console regardless of the originating crate.
        tracing::Level::TRACE => false,
    }
}

fn is_first_party_target(target: &str) -> bool {
    target == "viewport"
        || target.starts_with("acacia")
        || target.starts_with("acacia_")
        || target.starts_with("acacia-")
}

/// Shape-matches the Vulkan loader's own debug-utils messenger text (e.g.
/// `GENERAL [Loader Message (0x0)]` / `objects: (type: INSTANCE, hndl: ...)`),
/// which wgpu forwards verbatim regardless of severity intent. It is loader/
/// driver noise, not an application diagnostic.
fn is_vulkan_loader_noise(message: &str) -> bool {
    let trimmed = message.trim_start();
    trimmed.starts_with("GENERAL [")
        || trimmed.starts_with("VALIDATION [")
        || trimmed.starts_with("PERFORMANCE [")
        || trimmed.contains("objects: (type:")
}

/// The text of an entry: the event's message, then its other fields as
/// `name=value`, the way `tracing_subscriber`'s formatter writes them. The
/// `log.` fields that `tracing-log` adds to a bridged `log` record are left
/// out, as that formatter leaves them out.
#[derive(Default)]
struct EntryText {
    message: String,
    fields: Vec<String>,
}

impl EntryText {
    fn into_message(self) -> String {
        let mut parts = Vec::with_capacity(self.fields.len() + 1);
        if !self.message.is_empty() {
            parts.push(self.message);
        }
        parts.extend(self.fields);
        parts.join(" ")
    }
}

impl tracing::field::Visit for EntryText {
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        match field.name() {
            "message" => self.message = format!("{value:?}"),
            name if name.starts_with("log.") => {}
            name => self.fields.push(format!("{name}={value:?}")),
        }
    }

    fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
        if field.name() == "message" {
            self.message = value.to_owned();
        } else {
            self.record_debug(field, &value);
        }
    }
}

#[cfg(test)]
#[path = "tests/tracing_layer/mod.rs"]
mod tests;
