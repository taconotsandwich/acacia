//! A `tracing` subscriber layer that captures log events and forwards them
//! to the console's `LogCollectorSender`. This bridges Rust `tracing` logs
//! (including from third-party crates like wgpu, naga, etc.) into the
//! console pipeline.

use tracing::Event;
use tracing_subscriber::layer;

use crate::collector::LogCollectorSender;
use crate::entry::{LogEntry, LogLevel, LogSource};

/// A `tracing_subscriber::Layer` that sends log events to the console collector.
pub struct ConsoleTracingLayer {
    sender: LogCollectorSender,
}

impl ConsoleTracingLayer {
    pub fn new(sender: LogCollectorSender) -> Self {
        Self { sender }
    }
}

impl<S> layer::Layer<S> for ConsoleTracingLayer
where
    S: tracing::Subscriber,
{
    fn on_event(&self, event: &Event<'_>, _ctx: layer::Context<'_, S>) {
        let metadata = event.metadata();

        let level = match *metadata.level() {
            tracing::Level::ERROR => LogLevel::Error,
            tracing::Level::WARN => LogLevel::Warning,
            tracing::Level::INFO => LogLevel::Log,
            tracing::Level::DEBUG => LogLevel::Verbose,
            tracing::Level::TRACE => LogLevel::Verbose,
        };

        let mut message = String::new();
        let mut visitor = MessageVisitor(&mut message);
        event.record(&mut visitor);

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
            frame_number: 0,
            level,
            category: metadata.target().into(),
            message: message.into(),
            source,
            stack_trace,
            context_entity: None,
        };

        self.sender.send(entry);
    }
}

/// Visitor that extracts the message field from a tracing event.
struct MessageVisitor<'a>(&'a mut String);

impl<'a> tracing::field::Visit for MessageVisitor<'a> {
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        if field.name() == "message" {
            *self.0 = format!("{:?}", value);
        } else if self.0.is_empty() {
            *self.0 = format!("{} = {:?}", field.name(), value);
        }
    }

    fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
        if field.name() == "message" {
            *self.0 = value.to_string();
        } else if self.0.is_empty() {
            *self.0 = format!("{} = {}", field.name(), value);
        }
    }
}
