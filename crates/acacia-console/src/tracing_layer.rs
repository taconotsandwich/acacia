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

        let mut message = String::new();
        let mut visitor = MessageVisitor(&mut message);
        event.record(&mut visitor);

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_keeps_first_party_info() {
        assert!(should_capture(tracing::Level::INFO, "acacia_render", ""));
        assert!(should_capture(tracing::Level::DEBUG, "viewport", ""));
    }

    #[test]
    fn filter_drops_third_party_info_and_debug_noise() {
        assert!(!should_capture(tracing::Level::INFO, "wgpu_core", ""));
        assert!(!should_capture(tracing::Level::DEBUG, "naga", ""));
        assert!(!should_capture(tracing::Level::TRACE, "wgpu_hal", ""));
    }

    #[test]
    fn filter_keeps_third_party_warnings_and_errors() {
        assert!(should_capture(
            tracing::Level::WARN,
            "wgpu_core",
            "surface lost, recreating swapchain"
        ));
        assert!(should_capture(
            tracing::Level::ERROR,
            "naga",
            "shader compile failed"
        ));
    }

    #[test]
    fn filter_drops_trace_even_from_first_party() {
        // Per-frame draw-list diagnostics use trace; they must never reach the
        // console, including from acacia_* targets.
        assert!(!should_capture(
            tracing::Level::TRACE,
            "acacia_material",
            ""
        ));
        assert!(!should_capture(tracing::Level::TRACE, "viewport", ""));
        assert!(!should_capture(tracing::Level::TRACE, "wgpu_hal", ""));
    }

    #[test]
    fn filter_drops_vulkan_loader_noise_at_warn() {
        // Confirmed live dogfood spam (E25): the Vulkan loader's own
        // debug-utils messenger, forwarded by wgpu at WARN regardless of
        // whether validation layers are enabled.
        assert!(!should_capture(
            tracing::Level::WARN,
            "log",
            "GENERAL [Loader Message (0x0)]"
        ));
        assert!(!should_capture(
            tracing::Level::WARN,
            "log",
            "objects: (type: INSTANCE, hndl: 0x5638d5989990, name: ?)"
        ));
        assert!(!should_capture(
            tracing::Level::WARN,
            "log",
            "VALIDATION [UNASSIGNED-BestPractices]"
        ));
    }

    #[test]
    fn filter_keeps_real_warn_even_from_the_vulkan_source() {
        // Only the loader-noise message shape is dropped; a genuine Vulkan
        // warning from the same "log" target still reaches the user.
        assert!(should_capture(
            tracing::Level::WARN,
            "log",
            "swapchain image acquisition timed out"
        ));
    }

    #[test]
    fn filter_keeps_error_even_if_message_looks_like_loader_noise() {
        // ERROR always passes regardless of message shape or target, even if
        // it superficially resembles the loader-noise prefixes: a real error
        // must never be hidden.
        assert!(should_capture(
            tracing::Level::ERROR,
            "log",
            "GENERAL [Loader Message (0x0)]"
        ));
    }
}
