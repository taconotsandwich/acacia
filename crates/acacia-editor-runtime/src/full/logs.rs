use acacia_app::console_plugin::LogStoreResource;
use acacia_console::{LogLevel, LogSource};
use acacia_editor::play::{PlayLog, PlayLogLevel};

use super::session::PlaySession;

/// Drain newly produced console entries (including C# `Debug.Log`) from a
/// scripting session and convert them to [`PlayLog`]s for the editor console.
/// Returns empty for physics-only sessions.
pub(super) fn drain_session_logs(session: &mut PlaySession) -> Vec<PlayLog> {
    if session.scripting.is_none() {
        return Vec::new();
    }
    let last_id = session.scripting.as_ref().unwrap().last_log_id;
    let mut max_id = last_id;
    let mut out = Vec::new();
    if let Some(store) = session.app.world.get_resource::<LogStoreResource>() {
        for entry in store.0.entries_since(last_id) {
            max_id = max_id.max(entry.id);
            out.push(PlayLog::new(
                map_log_level(entry.level),
                entry.message.to_string(),
                log_source_label(&entry.source),
            ));
        }
    }
    session.scripting.as_mut().unwrap().last_log_id = max_id;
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
