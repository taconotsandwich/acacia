use std::path::PathBuf;
use std::process::Command;

use crate::manifest::CSharpManifest;

#[derive(Debug, thiserror::Error)]
pub enum WasmAotError {
    #[error("dotnet publish for WASM AOT failed: {0}")]
    PublishFailed(String),
    #[error("output WASM not found at {0}")]
    OutputNotFound(String),
    #[error("project file not found at {0}")]
    ProjectNotFound(String),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("wasm-experimental workload not installed")]
    WorkloadMissing,
}

/// Builds a .NET project into a WASM AOT module.
pub struct WasmAotBuilder {
    project_path: PathBuf,
    output_dir: PathBuf,
    configuration: String,
}

impl WasmAotBuilder {
    pub fn new(project_path: impl Into<PathBuf>) -> Self {
        Self {
            project_path: project_path.into(),
            output_dir: PathBuf::from("bin/wasm-aot"),
            configuration: "Release".to_owned(),
        }
    }

    pub fn output_dir(mut self, dir: impl Into<PathBuf>) -> Self {
        self.output_dir = dir.into();
        self
    }

    pub fn configuration(mut self, config: impl Into<String>) -> Self {
        self.configuration = config.into();
        self
    }

    /// Build only if source files have changed since the last build.
    ///
    /// Returns the cached output path immediately when nothing has changed.
    pub fn build_incremental(&self) -> Result<PathBuf, WasmAotError> {
        let manifest = CSharpManifest::new(&self.project_path);
        if !manifest.is_stale().unwrap_or(true) {
            return Ok(self.output_dir.clone());
        }
        let result = self.build()?;
        manifest.save().ok();
        Ok(result)
    }

    /// Run `dotnet publish` targeting browser-wasm with AOT compilation.
    /// Returns the path to the output directory containing WASM files.
    pub fn build(&self) -> Result<PathBuf, WasmAotError> {
        if !self.project_path.exists() {
            return Err(WasmAotError::ProjectNotFound(
                self.project_path.display().to_string(),
            ));
        }

        // Resolve to absolute paths so MSBuild's relative-path resolution
        // (relative to the csproj dir, not the process cwd) doesn't lose the
        // outputs. Before B.3 the BaseOutputPath redirect happened to keep
        // these inside .acacia-cache regardless of relativity; once the
        // redirect is gated off for browser-wasm, MSBuild starts following
        // its natural resolution and `-p:WasmMainJSPath=./build/...` ends up
        // looking in `<csproj-dir>/build/...` which doesn't exist.
        let output_dir = std::fs::canonicalize(&self.output_dir)
            .or_else(|_| {
                std::fs::create_dir_all(&self.output_dir)?;
                std::fs::canonicalize(&self.output_dir)
            })?;
        let main_js_path = output_dir
            .parent()
            .map(|dir| dir.join("acacia-browser-main.mjs"))
            .unwrap_or_else(|| output_dir.join("acacia-browser-main.mjs"));
        if let Some(parent) = main_js_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(
            &main_js_path,
            "import { dotnet } from './_framework/dotnet.js';\n\nconst { runMainAndExit } = await dotnet\n    .withDiagnosticTracing(false)\n    .create();\n\nawait runMainAndExit();\n",
        )?;

        // Don't pass `-o`. The WASM AOT pipeline needs the SDK's natural publish
        // layout (PublishDir under bin/Release/net10.0/browser-wasm/publish/) so
        // WasmAppBuilder + WebcilConverter can find the IL DLLs they convert to
        // webcil and copy into the final $(WasmAppDir)/_framework/. An explicit
        // `-o` previously hijacked PublishDir and broke that chain. WasmAppDir
        // is enough to direct the final bundle to our target dir.
        let output = Command::new("dotnet")
            .arg("publish")
            .arg(&self.project_path)
            .arg("-c")
            .arg(&self.configuration)
            .arg("-r")
            .arg("browser-wasm")
            .arg("-p:UsingBrowserRuntimeWorkload=true")
            .arg("-p:RunAOTCompilation=true")
            .arg("-p:PublishTrimmed=true")
            .arg("-p:OutputType=Exe")
            .arg("-p:AcaciaBrowserWasm=true")
            // The acacia_* PInvoke targets in Acacia.Engine.dll (acacia_mesh_renderer_set,
            // acacia_input_drain_events_with_payloads, etc.) bind at runtime via the
            // __acaciaManagedImports table that loader.js installs as a JS import
            // bridge -- wasm-ld cannot statically resolve them at link time. Pre-B.2
            // the bridge was generator-emitted and trim-dead so wasm-ld never saw
            // the PInvoke sites; post-B.2 the [JSExport] forwarders are trim roots
            // and the PInvoke call chain stays alive, so we need to tell wasm-ld
            // these are runtime-resolved.
            .arg("-p:WasmAllowUndefinedSymbols=true")
            .arg(format!("-p:WasmAppDir={}", output_dir.display()))
            .arg(format!("-p:WasmMainJSPath={}", main_js_path.display()))
            .output()?;

        let _ = std::fs::remove_file(&main_js_path);

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let stdout = String::from_utf8_lossy(&output.stdout);
            let msg = format!(
                "exit code: {:?}\nstdout: {}\nstderr: {}",
                output.status.code(),
                stdout,
                stderr,
            );

            if stderr.contains("workload") || stderr.contains("NETSDK") {
                return Err(WasmAotError::WorkloadMissing);
            }
            return Err(WasmAotError::PublishFailed(msg));
        }

        if !self.output_dir.exists() {
            return Err(WasmAotError::OutputNotFound(
                self.output_dir.display().to_string(),
            ));
        }

        Ok(self.output_dir.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builder_project_not_found() {
        let builder = WasmAotBuilder::new("/nonexistent/project.csproj");
        let result = builder.build();
        assert!(matches!(
            result.unwrap_err(),
            WasmAotError::ProjectNotFound(_)
        ));
    }

    #[test]
    fn builder_defaults() {
        let builder = WasmAotBuilder::new("test.csproj");
        assert_eq!(builder.configuration, "Release");
        assert_eq!(builder.output_dir, PathBuf::from("bin/wasm-aot"));
    }

    #[test]
    fn builder_customization() {
        let builder = WasmAotBuilder::new("test.csproj")
            .configuration("Debug")
            .output_dir("/custom/out");
        assert_eq!(builder.configuration, "Debug");
        assert_eq!(builder.output_dir, PathBuf::from("/custom/out"));
    }

    #[test]
    fn build_incremental_skips_when_not_stale() {
        let tmp = tempfile::tempdir().unwrap();
        let project_dir = tmp.path();

        let manifest = CSharpManifest::new(project_dir);
        manifest.save().unwrap();

        let expected_output = project_dir.join("out");
        let builder = WasmAotBuilder::new(project_dir).output_dir(&expected_output);

        let result = builder.build_incremental().unwrap();
        assert_eq!(result, expected_output);
    }
}
