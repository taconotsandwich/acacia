use acacia_api_desc::DescriptorRef;
use serde::{Deserialize, Serialize};

use crate::GraphElementId;

/// The code of the diagnostic for a required property that holds no value.
pub const GRAPH_REQUIRED_PROPERTY: &str = "graph.required_property";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiagnosticSeverity {
    Info,
    Warning,
    Error,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GraphQuickFix {
    pub key: DescriptorRef,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GraphDiagnostic {
    pub severity: DiagnosticSeverity,
    pub code: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub element: Option<GraphElementId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub property: Option<DescriptorRef>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fixes: Vec<GraphQuickFix>,
}

impl GraphDiagnostic {
    pub fn error(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            severity: DiagnosticSeverity::Error,
            code: code.into(),
            message: message.into(),
            element: None,
            property: None,
            fixes: Vec::new(),
        }
    }

    pub fn warning(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            severity: DiagnosticSeverity::Warning,
            code: code.into(),
            message: message.into(),
            element: None,
            property: None,
            fixes: Vec::new(),
        }
    }

    pub fn with_element(mut self, element: GraphElementId) -> Self {
        self.element = Some(element);
        self
    }

    pub fn with_property(mut self, property: DescriptorRef) -> Self {
        self.property = Some(property);
        self
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct GraphDiagnostics(Vec<GraphDiagnostic>);

impl GraphDiagnostics {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, diagnostic: GraphDiagnostic) {
        self.0.push(diagnostic);
    }

    pub fn extend(&mut self, diagnostics: impl IntoIterator<Item = GraphDiagnostic>) {
        self.0.extend(diagnostics);
    }

    pub fn iter(&self) -> impl Iterator<Item = &GraphDiagnostic> {
        self.0.iter()
    }

    pub fn as_slice(&self) -> &[GraphDiagnostic] {
        &self.0
    }

    pub fn into_vec(self) -> Vec<GraphDiagnostic> {
        self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn has_errors(&self) -> bool {
        self.0
            .iter()
            .any(|diagnostic| diagnostic.severity == DiagnosticSeverity::Error)
    }
}

impl IntoIterator for GraphDiagnostics {
    type Item = GraphDiagnostic;
    type IntoIter = std::vec::IntoIter<GraphDiagnostic>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.into_iter()
    }
}
