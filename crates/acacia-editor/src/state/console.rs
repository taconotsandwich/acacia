use std::time::SystemTime;

use acacia_import::{CompiledAssetDiagnostic, ImportFailure};

use super::{AssetEntry, EditorPanelSnapshot, EditorState, Node, Revised};

const REPORTED_ERROR_KEY_PREFIX: &str = "\0acacia:reported-error:";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ConsoleLevel {
    Info,
    Warn,
    Error,
}

impl ConsoleLevel {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Info => "Info",
            Self::Warn => "Warn",
            Self::Error => "Error",
        }
    }

    /// Member name matching C# `ConsoleLogLevel` for diagnostic event payloads.
    pub fn event_label(&self) -> &'static str {
        match self {
            Self::Info => "Log",
            Self::Warn => "Warning",
            Self::Error => "Error",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ConsoleEntry {
    pub level: ConsoleLevel,
    pub message: String,
    pub source: String,
    /// The name of the game of Play that said it, and `None` for what did not
    /// come from a game.
    pub instance: Option<String>,
    /// UTC wall-clock time when the entry was recorded in the editor. For game
    /// and engine log entries arriving over IPC or log channels (whose origin
    /// timestamps are relative to an unknown clock start), this is the time of
    /// arrival in the editor.
    pub timestamp: SystemTime,
    /// Frame number recorded for the entry, or `None` until stamped by
    /// `EditorState::push_console_entry`.
    pub frame: Option<u64>,
    /// Stack trace captured at the log's origin, if any.
    pub stack_trace: Option<String>,
}

impl ConsoleEntry {
    pub fn new(level: ConsoleLevel, message: impl Into<String>, source: impl Into<String>) -> Self {
        Self {
            level,
            message: message.into(),
            source: source.into(),
            instance: None,
            timestamp: SystemTime::now(),
            frame: None,
            stack_trace: None,
        }
    }

    pub fn info(message: impl Into<String>, source: impl Into<String>) -> Self {
        Self::new(ConsoleLevel::Info, message, source)
    }

    pub fn warn(message: impl Into<String>, source: impl Into<String>) -> Self {
        Self::new(ConsoleLevel::Warn, message, source)
    }

    pub fn error(message: impl Into<String>, source: impl Into<String>) -> Self {
        Self::new(ConsoleLevel::Error, message, source)
    }

    pub fn with_frame(mut self, frame: u64) -> Self {
        self.frame = Some(frame);
        self
    }

    pub fn with_stack_trace(mut self, stack_trace: Option<String>) -> Self {
        self.stack_trace = stack_trace.filter(|trace| !trace.is_empty());
        self
    }

    pub fn with_timestamp(mut self, timestamp: SystemTime) -> Self {
        self.timestamp = timestamp;
        self
    }
}

impl EditorState {
    pub fn clear_console(&mut self) {
        self.console_first_sequence += self.console_entries.len() as u64;
        self.console_entries = Revised::default();
        self.console_suppressed_sequences.clear();
        self.clear_reported_errors();
    }

    pub fn console_frame(&self) -> u64 {
        self.console_frame
    }

    pub fn set_console_frame(&mut self, frame: u64) {
        self.console_frame = frame;
    }

    pub fn advance_console_frame(&mut self) {
        self.console_frame = self.console_frame.saturating_add(1);
    }

    pub fn begin_console_event_suppression(&mut self) {
        self.console_event_suppression = self.console_event_suppression.saturating_add(1);
    }

    pub fn end_console_event_suppression(&mut self) {
        self.console_event_suppression = self.console_event_suppression.saturating_sub(1);
    }

    pub fn is_suppressing_console_events(&self) -> bool {
        self.console_event_suppression > 0
    }

    /// The sequence number the next pushed console entry will receive.
    pub fn console_next_sequence(&self) -> u64 {
        self.console_first_sequence + self.console_entries.len() as u64
    }

    /// Logged console entries from `from_sequence` onward that should be raised
    /// to `ConsoleEntryReceived` subscribers, paired with their monotonic
    /// sequence numbers. Entries pushed while running `ConsoleEntryReceived`
    /// handlers remain in the Console and are excluded here.
    pub fn console_entries_from(&self, from_sequence: u64) -> Vec<(u64, ConsoleEntry)> {
        let next = self.console_next_sequence();
        if from_sequence >= next {
            return Vec::new();
        }
        let start_sequence = from_sequence.max(self.console_first_sequence);
        let start_index = (start_sequence - self.console_first_sequence) as usize;
        self.console_entries[start_index..]
            .iter()
            .enumerate()
            .filter_map(|(offset, entry)| {
                let sequence = start_sequence + offset as u64;
                (!self.console_suppressed_sequences.contains(&sequence)).then(|| (sequence, entry.clone()))
            })
            .collect()
    }

    /// Append a console entry. Used to surface play-session logs to the editor
    /// console so an agent observes runtime output alongside editor messages.
    pub fn push_console_entry(&mut self, mut entry: ConsoleEntry) {
        if entry.frame.is_none() {
            entry.frame = Some(self.console_frame);
        }
        let sequence = self.console_first_sequence + self.console_entries.len() as u64;
        if self.console_event_suppression > 0 {
            self.console_suppressed_sequences.insert(sequence);
        }
        self.console_entries.push(entry);
        // Bound the console so a long session (or a chatty engine log stream
        // forwarded here) cannot grow it without limit; keep the most recent.
        // Trim down to a lower watermark when the cap is hit so the O(n) front
        // drain runs once per batch rather than on every push past the cap.
        const MAX_CONSOLE_ENTRIES: usize = 2000;
        const CONSOLE_TRIM_TO: usize = 1800;
        if self.console_entries.len() > MAX_CONSOLE_ENTRIES {
            let excess = self.console_entries.len() - CONSOLE_TRIM_TO;
            self.console_entries.drain(0..excess);
            self.console_first_sequence += excess as u64;
            let first = self.console_first_sequence;
            self.console_suppressed_sequences.retain(|&seq| seq >= first);
        }
    }

    pub fn report_error(&mut self, message: impl Into<String>, source: impl Into<String>) {
        self.push_console_entry(ConsoleEntry::error(message, source));
    }

    pub fn report_error_once(&mut self, key: impl Into<String>, message: impl Into<String>, source: impl Into<String>) {
        let key = format!("{REPORTED_ERROR_KEY_PREFIX}{}", key.into());
        if self.collapsed_sections.insert(key) {
            self.report_error(message, source);
        }
    }

    pub fn clear_reported_errors(&mut self) {
        self.collapsed_sections
            .retain(|key| !key.starts_with(REPORTED_ERROR_KEY_PREFIX));
    }

    pub fn report_info(&mut self, message: impl Into<String>, source: impl Into<String>) {
        self.push_console_entry(ConsoleEntry::info(message, source));
    }

    pub fn report_warn(&mut self, message: impl Into<String>, source: impl Into<String>) {
        self.push_console_entry(ConsoleEntry::warn(message, source));
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EditorDiagnosticSeverity {
    Info,
    Warn,
    Error,
}

impl EditorDiagnosticSeverity {
    pub fn label(self) -> &'static str {
        match self {
            Self::Info => "Info",
            Self::Warn => "Warn",
            Self::Error => "Error",
        }
    }

    fn console_level(self) -> ConsoleLevel {
        match self {
            Self::Info => ConsoleLevel::Info,
            Self::Warn => ConsoleLevel::Warn,
            Self::Error => ConsoleLevel::Error,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EditorDiagnosticCode {
    AssetImportFailed,
    MissingComponentDescriptor,
    MissingScriptBehavior,
    ScriptManifestUnavailable,
}

impl EditorDiagnosticCode {
    pub fn label(self) -> &'static str {
        match self {
            Self::AssetImportFailed => "AssetImportFailed",
            Self::MissingComponentDescriptor => "MissingComponentDescriptor",
            Self::MissingScriptBehavior => "MissingScriptBehavior",
            Self::ScriptManifestUnavailable => "ScriptManifestUnavailable",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum EditorDiagnosticScope {
    Project,
    Node {
        node_id: String,
        node_name: String,
    },
    Asset {
        asset_id: String,
        asset_path: String,
        /// The source field the diagnostic is about, by its path in the
        /// source document, such as `frames[2].sprite`.
        field: Option<String>,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EditorDiagnostic {
    pub code: EditorDiagnosticCode,
    pub severity: EditorDiagnosticSeverity,
    pub scope: EditorDiagnosticScope,
    pub source: String,
    pub subject: String,
    pub message: String,
    pub remedy: Option<String>,
}

impl EditorDiagnostic {
    pub(super) fn asset_import_failure(asset: &AssetEntry, failure: &ImportFailure) -> Self {
        Self {
            code: EditorDiagnosticCode::AssetImportFailed,
            severity: EditorDiagnosticSeverity::Error,
            scope: EditorDiagnosticScope::Asset {
                asset_id: asset.id.clone(),
                asset_path: asset.path.clone(),
                field: failure.field().map(str::to_owned),
            },
            source: "assets".to_string(),
            subject: asset.path.clone(),
            message: failure.to_string(),
            remedy: None,
        }
    }

    pub(super) fn compiled_asset_failure(asset: &AssetEntry, diagnostic: &CompiledAssetDiagnostic) -> Self {
        let message = if diagnostic.message.contains(&asset.path) {
            diagnostic.message.clone()
        } else {
            format!("{}: {}", asset.path, diagnostic.message)
        };
        Self {
            code: EditorDiagnosticCode::AssetImportFailed,
            severity: EditorDiagnosticSeverity::Error,
            scope: EditorDiagnosticScope::Asset {
                asset_id: asset.id.clone(),
                asset_path: asset.path.clone(),
                field: None,
            },
            source: "assets".to_string(),
            subject: asset.path.clone(),
            message,
            remedy: None,
        }
    }

    pub(super) fn missing_component(node: &Node, component: &str) -> Self {
        Self {
            code: EditorDiagnosticCode::MissingComponentDescriptor,
            severity: EditorDiagnosticSeverity::Warn,
            scope: EditorDiagnosticScope::Node {
                node_id: node.id.clone(),
                node_name: node.name.clone(),
            },
            source: "validation".to_string(),
            subject: component.to_string(),
            message: format!(
                "Node \"{}\" has missing component descriptor \"{}\".",
                node.name, component
            ),
            remedy: Some("Restore the package or component that defines this descriptor.".to_string()),
        }
    }

    pub(super) fn missing_script(node: &Node, script: &str) -> Self {
        Self {
            code: EditorDiagnosticCode::MissingScriptBehavior,
            severity: EditorDiagnosticSeverity::Warn,
            scope: EditorDiagnosticScope::Node {
                node_id: node.id.clone(),
                node_name: node.name.clone(),
            },
            source: "validation".to_string(),
            subject: script.to_string(),
            message: format!("Node \"{}\" has missing script behavior \"{}\".", node.name, script),
            remedy: Some("Run Build Scripts or restore the script.".to_string()),
        }
    }

    pub(super) fn script_manifest_unavailable(reason: &str) -> Self {
        Self {
            code: EditorDiagnosticCode::ScriptManifestUnavailable,
            severity: EditorDiagnosticSeverity::Warn,
            scope: EditorDiagnosticScope::Project,
            source: "validation".to_string(),
            subject: "behavior_manifest.json".to_string(),
            message: format!("Script manifest is unavailable: {reason}"),
            remedy: Some("Run Build Scripts to regenerate script discovery.".to_string()),
        }
    }

    pub fn node_id(&self) -> Option<&str> {
        match &self.scope {
            EditorDiagnosticScope::Node { node_id, .. } => Some(node_id.as_str()),
            EditorDiagnosticScope::Project | EditorDiagnosticScope::Asset { .. } => None,
        }
    }

    pub fn node_name(&self) -> Option<&str> {
        match &self.scope {
            EditorDiagnosticScope::Node { node_name, .. } => Some(node_name.as_str()),
            EditorDiagnosticScope::Project | EditorDiagnosticScope::Asset { .. } => None,
        }
    }

    pub fn asset_id(&self) -> Option<&str> {
        match &self.scope {
            EditorDiagnosticScope::Asset { asset_id, .. } => Some(asset_id.as_str()),
            EditorDiagnosticScope::Project | EditorDiagnosticScope::Node { .. } => None,
        }
    }

    pub fn asset_path(&self) -> Option<&str> {
        match &self.scope {
            EditorDiagnosticScope::Asset { asset_path, .. } => Some(asset_path.as_str()),
            EditorDiagnosticScope::Project | EditorDiagnosticScope::Node { .. } => None,
        }
    }

    /// The source field of the asset the diagnostic is about, when it names
    /// one.
    pub fn asset_field(&self) -> Option<&str> {
        match &self.scope {
            EditorDiagnosticScope::Asset { field, .. } => field.as_deref(),
            EditorDiagnosticScope::Project | EditorDiagnosticScope::Node { .. } => None,
        }
    }

    pub fn scope_label(&self) -> &'static str {
        match self.scope {
            EditorDiagnosticScope::Project => "Project",
            EditorDiagnosticScope::Node { .. } => "Node",
            EditorDiagnosticScope::Asset { .. } => "Asset",
        }
    }

    pub fn console_entry(&self) -> ConsoleEntry {
        let mut message = self.message.clone();
        if let Some(remedy) = &self.remedy {
            message.push(' ');
            message.push_str(remedy);
        }
        ConsoleEntry::new(self.severity.console_level(), message, self.source.clone())
    }
}

pub fn console_entries_with_diagnostics(snapshot: &EditorPanelSnapshot) -> Vec<ConsoleEntry> {
    let mut entries = snapshot.console_entries.to_vec();
    entries.extend(snapshot.diagnostics.iter().map(EditorDiagnostic::console_entry));
    entries
}

#[cfg(test)]
#[path = "../tests/state/console/mod.rs"]
mod tests;
