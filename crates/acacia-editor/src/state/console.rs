use super::{EditorPanelSnapshot, Node};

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
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ConsoleEntry {
    pub level: ConsoleLevel,
    pub message: String,
    pub source: String,
}

impl ConsoleEntry {
    pub fn info(message: impl Into<String>, source: impl Into<String>) -> Self {
        Self {
            level: ConsoleLevel::Info,
            message: message.into(),
            source: source.into(),
        }
    }

    pub fn warn(message: impl Into<String>, source: impl Into<String>) -> Self {
        Self {
            level: ConsoleLevel::Warn,
            message: message.into(),
            source: source.into(),
        }
    }

    pub fn error(message: impl Into<String>, source: impl Into<String>) -> Self {
        Self {
            level: ConsoleLevel::Error,
            message: message.into(),
            source: source.into(),
        }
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
    MissingComponentDescriptor,
    MissingScriptBehavior,
    ScriptManifestUnavailable,
}

impl EditorDiagnosticCode {
    pub fn label(self) -> &'static str {
        match self {
            Self::MissingComponentDescriptor => "MissingComponentDescriptor",
            Self::MissingScriptBehavior => "MissingScriptBehavior",
            Self::ScriptManifestUnavailable => "ScriptManifestUnavailable",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum EditorDiagnosticScope {
    Project,
    Node { node_id: String, node_name: String },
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
            remedy: Some(
                "Restore the package or component that defines this descriptor.".to_string(),
            ),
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
            message: format!(
                "Node \"{}\" has missing script behavior \"{}\".",
                node.name, script
            ),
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
            EditorDiagnosticScope::Project => None,
        }
    }

    pub fn node_name(&self) -> Option<&str> {
        match &self.scope {
            EditorDiagnosticScope::Node { node_name, .. } => Some(node_name.as_str()),
            EditorDiagnosticScope::Project => None,
        }
    }

    pub fn scope_label(&self) -> &'static str {
        match self.scope {
            EditorDiagnosticScope::Project => "Project",
            EditorDiagnosticScope::Node { .. } => "Node",
        }
    }

    pub fn console_entry(&self) -> ConsoleEntry {
        let mut message = self.message.clone();
        if let Some(remedy) = &self.remedy {
            message.push(' ');
            message.push_str(remedy);
        }
        ConsoleEntry {
            level: self.severity.console_level(),
            message,
            source: self.source.clone(),
        }
    }
}

pub fn console_entries_with_diagnostics(snapshot: &EditorPanelSnapshot) -> Vec<ConsoleEntry> {
    let mut entries = snapshot.console_entries.clone();
    entries.extend(
        snapshot
            .diagnostics
            .iter()
            .map(EditorDiagnostic::console_entry),
    );
    entries
}
