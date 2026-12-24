use crate::editor_services::EditorServices;
use acacia_console::CommandResult;
use acacia_editor::state::ConsoleEntry;
use acacia_profiler::trace_export::export_chrome_trace;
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
            CommandResult::Ok(Some(message)) => session.push_console_entry(ConsoleEntry::info(message, "command")),
            CommandResult::Error(error) => session.push_console_entry(ConsoleEntry::error(error, "command")),
            CommandResult::Ok(None) => {}
        }
    }

    pub fn select_profiler_frame(&self, frame: u64) {
        self.session()
            .borrow_mut()
            .presentation_mut()
            .profiler
            .select_frame(frame);
    }

    pub fn follow_live_profiler(&self, enabled: bool) {
        self.session().borrow_mut().presentation_mut().profiler.follow_live = enabled;
    }

    pub fn set_profiler_target(&self, target: acacia_profiler::ProfilerTarget) {
        self.session().borrow_mut().set_profiler_target(target);
    }

    pub fn set_profiling_enabled(&self, enabled: bool) {
        let target = self.session().borrow().profiler_target();
        match target {
            acacia_profiler::ProfilerTarget::EditorViewport => {
                self.render().set_profiling_enabled(enabled);
            }
            acacia_profiler::ProfilerTarget::PlayMode | acacia_profiler::ProfilerTarget::Remote => {
                let _ = self.session().borrow_mut().command_profiler_enabled(target, enabled);
            }
        }
    }

    pub fn set_profiler_gpu_enabled(&self, enabled: bool) {
        let target = {
            let mut session = self.session().borrow_mut();
            session.set_profiler_gpu_enabled(enabled);
            session.profiler_target()
        };
        match target {
            acacia_profiler::ProfilerTarget::EditorViewport => {
                self.render().set_profiler_gpu_enabled(enabled);
            }
            acacia_profiler::ProfilerTarget::PlayMode | acacia_profiler::ProfilerTarget::Remote => {
                let mut session = self.session().borrow_mut();
                let mut cfg = session.inspect_profiler_config(target).unwrap_or_else(|_| {
                    let view = &session.presentation().profiler;
                    acacia_profiler::ProfilerConfig {
                        enabled: false,
                        detail_level: view.detail_level,
                        gpu_profiling: enabled,
                        ring_buffer_capacity: self.render().profiler_config().ring_buffer_capacity,
                    }
                });
                cfg.gpu_profiling = enabled;
                let _ = session.command_profiler_config(target, cfg);
            }
        }
    }

    pub fn set_profiler_detail_level(&self, level: acacia_profiler::ProfilerDetailLevel) {
        let target = {
            let mut session = self.session().borrow_mut();
            session.set_profiler_detail_level(level);
            session.profiler_target()
        };
        match target {
            acacia_profiler::ProfilerTarget::EditorViewport => {
                self.render().set_profiler_detail_level(level);
            }
            acacia_profiler::ProfilerTarget::PlayMode | acacia_profiler::ProfilerTarget::Remote => {
                let mut session = self.session().borrow_mut();
                let mut cfg = session.inspect_profiler_config(target).unwrap_or_else(|_| {
                    let view = &session.presentation().profiler;
                    acacia_profiler::ProfilerConfig {
                        enabled: false,
                        detail_level: level,
                        gpu_profiling: view.gpu_profiling,
                        ring_buffer_capacity: self.render().profiler_config().ring_buffer_capacity,
                    }
                });
                cfg.detail_level = level;
                let _ = session.command_profiler_config(target, cfg);
            }
        }
    }

    /// The trace of the profiler's target, or none when the target has none to
    /// give, for the reason the Console then shows.
    pub fn prepare_trace_export(&self) -> Option<TraceExport> {
        let mut session = self.session().borrow_mut();
        let target = session.profiler_target();
        let frames = if target == acacia_profiler::ProfilerTarget::EditorViewport {
            Ok(self.render().profiler_frames(0, u64::MAX))
        } else {
            session.inspect_profiler_frames(target, 0, u64::MAX)
        };
        let reason = match frames {
            Ok(frames) if frames.is_empty() => "the profiler has recorded no frames".to_owned(),
            Ok(frames) => return Some(TraceExport(export_chrome_trace(&frames))),
            Err(error) => error.to_string(),
        };
        session.push_console_entry(ConsoleEntry::error(
            format!("Failed to export the profile: {reason}"),
            "profiler",
        ));
        None
    }

    pub fn export_trace(&self, trace: TraceExport, path: &Path) {
        let entry = match std::fs::write(path, trace.0) {
            Ok(()) => ConsoleEntry::info(format!("Exported profile to {}", path.display()), "profiler"),
            Err(error) => ConsoleEntry::error(
                format!("Failed to write trace to {}: {error}", path.display()),
                "profiler",
            ),
        };
        self.session().borrow_mut().push_console_entry(entry);
    }
}
