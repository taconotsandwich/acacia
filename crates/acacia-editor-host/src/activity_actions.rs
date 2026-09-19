use crate::editor_services::EditorServices;
use acacia_console::CommandResult;
use acacia_editor::state::ConsoleEntry;
use std::path::Path;

/// A trace is captured when export is requested, before a native file dialog
/// can keep the editor rendering and replace the selected frame history.
pub struct TraceExport(String);

impl EditorServices {
    pub fn submit_console_command(&self, input: &str) {
        let input = input.trim();
        if input.is_empty() {
            return;
        }
        let result = self.render().execute_viewport_command(input);
        let mut session = self.session().borrow_mut();
        session.push_console_entry(ConsoleEntry::info(format!("> {input}"), "command"));
        match result {
            CommandResult::Ok(Some(message)) => {
                session.push_console_entry(ConsoleEntry::info(message, "command"))
            }
            CommandResult::Error(error) => {
                session.push_console_entry(ConsoleEntry::error(error, "command"))
            }
            CommandResult::Ok(None) => {}
        }
    }

    pub fn select_profiler_frame(&self, frame: i32) {
        self.session()
            .borrow_mut()
            .presentation_mut()
            .profiler
            .select_frame(frame.max(0) as u64);
    }

    pub fn follow_live_profiler(&self, enabled: bool) {
        self.session()
            .borrow_mut()
            .presentation_mut()
            .profiler
            .follow_live = enabled;
    }

    pub fn set_profiling_enabled(&self, enabled: bool) {
        self.session()
            .borrow_mut()
            .presentation_mut()
            .profiler
            .enabled = enabled;
        self.render().set_profiling_enabled(enabled);
    }

    pub fn prepare_trace_export(&self) -> TraceExport {
        TraceExport(self.render().trace_snapshot())
    }

    pub fn export_trace(&self, trace: TraceExport, path: &Path) {
        let entry = match std::fs::write(path, trace.0) {
            Ok(()) => ConsoleEntry::info(
                format!("Exported profile to {}", path.display()),
                "profiler",
            ),
            Err(error) => ConsoleEntry::error(
                format!("Failed to write trace to {}: {error}", path.display()),
                "profiler",
            ),
        };
        self.session().borrow_mut().push_console_entry(entry);
    }
}
