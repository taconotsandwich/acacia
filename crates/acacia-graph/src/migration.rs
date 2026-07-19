use acacia_api_desc::DescriptorRef;

use crate::GraphDocument;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GraphMigrationScope {
    Format,
    Domain(DescriptorRef),
    NodeKind(DescriptorRef),
}

#[derive(Debug, Clone, PartialEq)]
pub struct GraphMigrationResult {
    pub document: GraphDocument,
    pub notes: Vec<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum GraphMigrationError {
    #[error("migration cannot handle version {actual}; expected {expected}")]
    VersionMismatch { expected: u32, actual: u32 },
    #[error("graph migration failed: {0}")]
    Failed(String),
}

/// A pure migration seam. Callers run it on a copy and later commit the result
/// through the editor transaction/journal layer; migration itself never writes.
pub trait GraphMigration: Send + Sync {
    fn scope(&self) -> GraphMigrationScope;
    fn source_version(&self) -> u32;
    fn target_version(&self) -> u32;
    fn migrate(&self, graph: &GraphDocument) -> Result<GraphMigrationResult, GraphMigrationError>;
}
