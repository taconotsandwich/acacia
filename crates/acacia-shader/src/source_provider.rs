use crate::error::ShaderError;
use std::collections::HashMap;

/// Provides WGSL source text for shader files by canonical path.
pub trait ShaderSourceProvider: Send + Sync {
    /// Read the source text for the given canonical path.
    /// Returns `ShaderError::ImportNotFound` if the path does not exist,
    /// or `ShaderError::Provider` for I/O or other read errors.
    fn read(&self, path: &str) -> Result<String, ShaderError>;
}

/// In-memory shader source provider backed by a HashMap. Useful for testing.
#[derive(Default)]
pub struct InMemorySourceProvider {
    sources: HashMap<String, String>,
}

impl InMemorySourceProvider {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&mut self, path: impl Into<String>, source: impl Into<String>) -> &mut Self {
        self.sources.insert(path.into(), source.into());
        self
    }
}

impl ShaderSourceProvider for InMemorySourceProvider {
    fn read(&self, path: &str) -> Result<String, ShaderError> {
        self.sources
            .get(path)
            .cloned()
            .ok_or_else(|| ShaderError::ImportNotFound {
                path: path.to_string(),
            })
    }
}

#[cfg(test)]
#[path = "tests/source_provider/mod.rs"]
mod tests;
