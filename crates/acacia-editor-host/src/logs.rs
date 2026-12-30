use std::sync::OnceLock;
use std::task::Waker;

use acacia_console::{
    ConsoleLogSubscription, ConsoleLogSubscriptions, ConsoleTracingLayer, LogCollectorReceiver, LogCollectorSender,
    LogEntry, LogLevel,
};
use acacia_editor::session::EditorSession;
use acacia_editor::state::ConsoleEntry;

fn headless_logs() -> &'static ConsoleLogSubscriptions {
    static SUBSCRIPTIONS: OnceLock<ConsoleLogSubscriptions> = OnceLock::new();
    SUBSCRIPTIONS.get_or_init(Default::default)
}

/// Tracing layer forwarding events to every live headless [`crate::editor_services::EditorServices`] console.
pub fn console_tracing_layer() -> ConsoleTracingLayer {
    ConsoleTracingLayer::subscribed(headless_logs().clone())
}

pub(crate) fn subscribe_headless_logs(sender: LogCollectorSender) -> ConsoleLogSubscription {
    headless_logs().subscribe(sender)
}

pub struct LogService {
    receiver: LogCollectorReceiver,
}

impl LogService {
    pub fn new(receiver: LogCollectorReceiver) -> Self {
        Self { receiver }
    }

    /// Wake `waker` when an entry waits to be drained.
    pub(crate) fn set_waker(&self, waker: Waker) {
        self.receiver.set_waker(waker);
    }

    pub fn drain_into(&mut self, session: &mut EditorSession, limit: usize) -> usize {
        let entries = self.receiver.drain_collected(limit);
        for collected in &entries {
            if collected.suppress_event {
                session.begin_console_event_suppression();
            }
            session.push_console_entry(log_entry_to_console(&collected.entry));
            if collected.suppress_event {
                session.end_console_event_suppression();
            }
        }
        entries.len()
    }
}

/// Map an engine log entry to an editor console entry. The log category (the
/// `tracing` target) becomes the console source. Entries without an origin
/// frame keep `frame: None` so `push_console_entry` stamps the editor frame.
pub fn log_entry_to_console(entry: &LogEntry) -> ConsoleEntry {
    let message = entry.message.to_string();
    let source = entry.category.to_string();
    let mut console = match entry.level {
        LogLevel::Warning => ConsoleEntry::warn(message, source),
        LogLevel::Error | LogLevel::Assert => ConsoleEntry::error(message, source),
        LogLevel::Verbose | LogLevel::Log => ConsoleEntry::info(message, source),
    }
    .with_stack_trace(entry.stack_trace.clone());
    if let Some(frame) = entry.frame_number {
        console = console.with_frame(frame);
    }
    console
}
