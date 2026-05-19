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
mod tests {
    use super::*;

    #[test]
    fn provider_read_success() {
        let mut provider = InMemorySourceProvider::new();
        provider.insert("shaders/main.wgsl", "fn main() {}");

        let result = provider
            .read("shaders/main.wgsl")
            .expect("should find source");
        assert_eq!(result, "fn main() {}");
    }

    #[test]
    fn provider_read_not_found() {
        let provider = InMemorySourceProvider::new();

        let err = provider
            .read("shaders/missing.wgsl")
            .expect_err("should not find source");
        match err {
            ShaderError::ImportNotFound { path } => {
                assert_eq!(path, "shaders/missing.wgsl");
            }
            other => panic!("expected ImportNotFound, got: {other}"),
        }
    }

    #[test]
    fn provider_exact_content() {
        let source = r#"// Vertex shader
@vertex
fn vs_main(@builtin(vertex_index) idx: u32) -> @builtin(position) vec4<f32> {
    var positions = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>( 3.0, -1.0),
        vec2<f32>(-1.0,  3.0),
    );
    let pos = positions[idx];
    return vec4<f32>(pos, 0.0, 1.0);
}
"#;

        let mut provider = InMemorySourceProvider::new();
        provider.insert("shaders/fullscreen.wgsl", source);

        let result = provider
            .read("shaders/fullscreen.wgsl")
            .expect("should find source");
        assert_eq!(result, source);
    }
}
