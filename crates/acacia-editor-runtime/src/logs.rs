use acacia_app::console_plugin::collect_logs_since;
use acacia_console::{LogLevel, LogSource};
use acacia_editor_play::{PlayLog, PlayLogLevel};

use super::session::PlaySession;

/// Drain newly produced console entries (including C# `Debug.Log`) from a
/// scripting session and convert them to [`PlayLog`]s for the editor console.
/// Returns empty for physics-only sessions.
pub(super) fn drain_session_logs(session: &mut PlaySession) -> Vec<PlayLog> {
    let Some(scripting) = session.scripting.as_mut() else {
        return Vec::new();
    };
    let captured = collect_logs_since(&mut session.app.world, scripting.next_log_id);
    scripting.next_log_id = captured.next_id;
    let mut out = captured
        .entries
        .into_iter()
        .map(|entry| {
            let mut log = PlayLog::new(
                map_log_level(entry.level),
                entry.message.to_string(),
                log_source_label(&entry.source),
            )
            .with_stack_trace(entry.stack_trace);
            if let Some(frame) = entry.frame_number {
                log = log.with_frame(frame);
            }
            log
        })
        .collect::<Vec<_>>();
    if !captured.complete && !scripting.log_loss_reported {
        scripting.log_loss_reported = true;
        out.push(PlayLog::new(
            PlayLogLevel::Error,
            "Runtime log capture is incomplete; some console entries were discarded.",
            "engine",
        ));
    }
    out
}

fn map_log_level(level: LogLevel) -> PlayLogLevel {
    match level {
        LogLevel::Warning => PlayLogLevel::Warn,
        LogLevel::Error | LogLevel::Assert => PlayLogLevel::Error,
        LogLevel::Verbose | LogLevel::Log => PlayLogLevel::Info,
    }
}

fn log_source_label(source: &LogSource) -> String {
    match source {
        LogSource::CSharp { file, line } => format!("csharp:{file}:{line}"),
        LogSource::Rust { module, .. } => format!("rust:{module}"),
        LogSource::Engine => "engine".to_string(),
    }
}
