use std::time::{SystemTime, UNIX_EPOCH};

use acacia_editor::host::profiler_routes;
use acacia_editor::state::ConsoleEntry;
use acacia_editor_protocol::EditorHostValue;

use super::{EditorEvent, asset_changes_json};

impl EditorEvent {
    pub fn to_json(&self) -> String {
        let kind = self.kind();
        match self {
            Self::PlayModeChanged(state) => {
                serde_json::json!({ "kind": kind, "state": state })
            }
            Self::WorldChanged {
                previous_path,
                current_path,
            } => serde_json::json!({
                "kind": kind,
                "previousPath": previous_path,
                "currentPath": current_path,
            }),
            Self::HierarchyChanged {
                added,
                removed,
                modified,
            } => serde_json::json!({
                "kind": kind,
                "added": added,
                "removed": removed,
                "modified": modified,
            }),
            Self::UndoChanged {
                can_undo,
                can_redo,
                next_undo_label,
                next_redo_label,
            } => serde_json::json!({
                "kind": kind,
                "canUndo": can_undo,
                "canRedo": can_redo,
                "nextUndoLabel": next_undo_label,
                "nextRedoLabel": next_redo_label,
            }),
            Self::Terrain2DPointSelectionChanged | Self::TilemapBrushChanged => {
                serde_json::json!({ "kind": kind })
            }
            Self::SelectionChanged { previous, current } => serde_json::json!({
                "kind": kind,
                "previous": previous,
                "current": current,
            }),
            Self::BuildStarted(build) => {
                serde_json::json!({ "kind": kind, "build": build.to_json() })
            }
            Self::BuildFinished(report) => report.to_json("kind", kind),
            Self::AssetsChanged(changes) => serde_json::json!({
                "kind": kind,
                "changes": asset_changes_json(changes),
            }),
            Self::ConsoleEntryReceived { id, entry } => serde_json::json!({
                "kind": kind,
                "entry": console_entry_event_json(*id, entry),
            }),
            Self::ProfilerFrameReceived(frame) => serde_json::json!({
                "kind": kind,
                "frame": host_value_to_json(profiler_routes::profiler_frame_value(frame)),
            }),
        }
        .to_string()
    }
}

fn host_value_to_json(value: EditorHostValue) -> serde_json::Value {
    match value {
        EditorHostValue::Null => serde_json::Value::Null,
        EditorHostValue::Bool(v) => serde_json::Value::Bool(v),
        EditorHostValue::I64(v) => serde_json::Value::Number(v.into()),
        EditorHostValue::U64(v) => serde_json::Value::Number(v.into()),
        EditorHostValue::F64(v) => serde_json::Number::from_f64(if v.is_finite() { v } else { 0.0 })
            .map_or(serde_json::Value::Null, serde_json::Value::Number),
        EditorHostValue::String(v) => serde_json::Value::String(v),
        EditorHostValue::List(values) => serde_json::Value::Array(values.into_iter().map(host_value_to_json).collect()),
        EditorHostValue::Object(fields) => {
            serde_json::Value::Object(fields.into_iter().map(|(k, v)| (k, host_value_to_json(v))).collect())
        }
    }
}

fn console_entry_event_json(id: u64, entry: &ConsoleEntry) -> serde_json::Value {
    serde_json::json!({
        "id": id,
        "timestamp": format_utc_rfc3339(entry.timestamp),
        "frame": entry.frame.unwrap_or(0),
        "level": entry.level.event_label(),
        "category": entry.source,
        "message": entry.message,
        "source": entry.instance.as_deref().unwrap_or("editor"),
        "stackTrace": entry.stack_trace,
    })
}

/// Format a UTC wall-clock instant as RFC 3339 (ISO 8601 extended) with up to
/// 100-nanosecond tick precision matching .NET `DateTimeOffset`.
pub(super) fn format_utc_rfc3339(time: SystemTime) -> String {
    let duration = time.duration_since(UNIX_EPOCH).unwrap_or_default();
    let unix_seconds = duration.as_secs();
    let subsec_ticks = duration.subsec_nanos() / 100;
    let (days, seconds) = (unix_seconds / 86_400, unix_seconds % 86_400);
    // Howard Hinnant's civil_from_days for days since 1970-01-01.
    let shifted = days + 719_468;
    let era = shifted / 146_097;
    let day_of_era = shifted % 146_097;
    let year_of_era = (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = year_of_era + era * 400 + u64::from(month <= 2);
    let (hour, minute, second) = (seconds / 3_600, seconds / 60 % 60, seconds % 60);
    if subsec_ticks == 0 {
        format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
    } else {
        format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{subsec_ticks:07}Z")
    }
}
