use std::path::PathBuf;

use crate::wasm_aot::{WasmAotBuilder, WasmAotError};

/// Paths to all artifacts produced by a successful WASM bundle operation.
#[derive(Debug)]
pub struct WasmBuildOutput {
    pub engine_wasm: PathBuf,
    pub scripts_wasm: PathBuf,
    pub loader_js: PathBuf,
    pub index_html: PathBuf,
}

/// Bundles the Rust engine WASM and C# scripts WASM together with a JS loader
/// and an HTML entry point.
pub struct WasmBundler {
    engine_wasm: PathBuf,
    scripts_project: PathBuf,
    output_dir: PathBuf,
}

#[derive(Debug, thiserror::Error)]
pub enum WasmBundleError {
    #[error("scripts build failed: {0}")]
    ScriptsBuild(#[from] WasmAotError),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("engine WASM not found at {0}")]
    EngineWasmNotFound(String),
}

impl WasmBundler {
    pub fn new(
        engine_wasm: impl Into<PathBuf>,
        scripts_project: impl Into<PathBuf>,
        output_dir: impl Into<PathBuf>,
    ) -> Self {
        Self {
            engine_wasm: engine_wasm.into(),
            scripts_project: scripts_project.into(),
            output_dir: output_dir.into(),
        }
    }

    pub fn bundle(&self) -> Result<WasmBuildOutput, WasmBundleError> {
        if !self.engine_wasm.exists() {
            return Err(WasmBundleError::EngineWasmNotFound(
                self.engine_wasm.display().to_string(),
            ));
        }

        let scripts_dir = WasmAotBuilder::new(&self.scripts_project)
            .output_dir(self.output_dir.join("scripts"))
            .build()?;

        std::fs::create_dir_all(&self.output_dir)?;
        let engine_dest = self.output_dir.join("engine.wasm");
        std::fs::copy(&self.engine_wasm, &engine_dest)?;

        let loader_content =
            crate::wasm_loader::generate_loader("engine.wasm", "scripts/output.wasm", 256, 16384);
        let loader_path = self.output_dir.join("loader.js");
        std::fs::write(&loader_path, &loader_content)?;

        let html = generate_index_html();
        let html_path = self.output_dir.join("index.html");
        std::fs::write(&html_path, &html)?;

        Ok(WasmBuildOutput {
            engine_wasm: engine_dest,
            scripts_wasm: scripts_dir.join("output.wasm"),
            loader_js: loader_path,
            index_html: html_path,
        })
    }
}

fn generate_index_html() -> String {
    r#"<!DOCTYPE html>
<html>
<head>
    <meta charset="utf-8">
    <title>Acacia Engine</title>
</head>
<body>
    <canvas id="canvas" width="1280" height="720"></canvas>
    <script src="loader.js"></script>
</body>
</html>"#
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundler_new_stores_paths() {
        let bundler = WasmBundler::new(
            "/path/to/engine.wasm",
            "/path/to/scripts",
            "/path/to/output",
        );
        assert_eq!(bundler.engine_wasm, PathBuf::from("/path/to/engine.wasm"));
        assert_eq!(bundler.scripts_project, PathBuf::from("/path/to/scripts"));
        assert_eq!(bundler.output_dir, PathBuf::from("/path/to/output"));
    }

    #[test]
    fn bundle_returns_engine_wasm_not_found_when_missing() {
        let bundler = WasmBundler::new(
            "/nonexistent/engine.wasm",
            "/nonexistent/scripts",
            "/tmp/out",
        );
        let err = bundler.bundle().unwrap_err();
        assert!(
            matches!(err, WasmBundleError::EngineWasmNotFound(_)),
            "expected EngineWasmNotFound, got: {:?}",
            err
        );
    }

    #[test]
    fn bundle_error_message_contains_path() {
        let bundler = WasmBundler::new(
            "/nonexistent/engine.wasm",
            "/nonexistent/scripts",
            "/tmp/out",
        );
        let err = bundler.bundle().unwrap_err();
        assert!(err.to_string().contains("/nonexistent/engine.wasm"));
    }

    #[test]
    fn generate_index_html_has_canvas() {
        let html = generate_index_html();
        assert!(html.contains(r#"<canvas id="canvas""#));
        assert!(html.contains(r#"width="1280""#));
        assert!(html.contains(r#"height="720""#));
    }

    #[test]
    fn generate_index_html_loads_loader_js() {
        let html = generate_index_html();
        assert!(html.contains(r#"<script src="loader.js"></script>"#));
    }
}
