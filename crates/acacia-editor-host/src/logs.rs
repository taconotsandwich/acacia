use acacia_console::{LogCollectorReceiver, LogEntry, LogLevel};
use acacia_editor::session::EditorSession;
use acacia_editor::state::ConsoleEntry;

pub struct LogService {
    receiver: LogCollectorReceiver,
}

impl LogService {
    pub fn new(receiver: LogCollectorReceiver) -> Self {
        Self { receiver }
    }

    pub fn drain_into(&mut self, session: &mut EditorSession, limit: usize) -> usize {
        let entries = self.receiver.drain(limit);
        for entry in &entries {
            session.push_console_entry(log_entry_to_console(entry));
        }
        entries.len()
    }
}

/// Map an engine log entry to an editor console entry. The log category (the
/// `tracing` target) becomes the console source.
pub fn log_entry_to_console(entry: &LogEntry) -> ConsoleEntry {
    let message = entry.message.to_string();
    let source = entry.category.to_string();
    match entry.level {
        LogLevel::Warning => ConsoleEntry::warn(message, source),
        LogLevel::Error | LogLevel::Assert => ConsoleEntry::error(message, source),
        LogLevel::Verbose | LogLevel::Log => ConsoleEntry::info(message, source),
    }
}
