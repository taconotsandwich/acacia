use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelSourceDependencyKind {
    Auxiliary,
    Texture,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelSourceDependency {
    reference: String,
    source_path: PathBuf,
    kind: ModelSourceDependencyKind,
}

impl ModelSourceDependency {
    pub fn auxiliary(reference: impl Into<String>, source_path: impl Into<PathBuf>) -> Self {
        Self {
            reference: reference.into(),
            source_path: source_path.into(),
            kind: ModelSourceDependencyKind::Auxiliary,
        }
    }

    pub fn texture(reference: impl Into<String>, source_path: impl Into<PathBuf>) -> Self {
        Self {
            reference: reference.into(),
            source_path: source_path.into(),
            kind: ModelSourceDependencyKind::Texture,
        }
    }

    pub fn reference(&self) -> &str {
        &self.reference
    }

    pub fn source_path(&self) -> &Path {
        &self.source_path
    }

    pub fn kind(&self) -> ModelSourceDependencyKind {
        self.kind
    }

    pub fn is_texture(&self) -> bool {
        self.kind == ModelSourceDependencyKind::Texture
    }
}
