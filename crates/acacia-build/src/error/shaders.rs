use acacia_core::AssetId;

/// One Stage 2 compiled shader or material failure recorded in an import manifest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompiledShaderFailure {
    pub path: String,
    pub message: String,
    pub asset_id: AssetId,
}

/// Engine shader corpus and project shader/material Stage 2 validation failures.
#[derive(Debug, thiserror::Error)]
pub enum ShaderBuildError {
    #[cfg(feature = "acacia-rendering")]
    #[error(transparent)]
    Corpus(#[from] acacia_shader_aot::CorpusError),

    #[error(
        "import target '{target}' has no matching Stage 2 shader and material compilation; \
         import the project for '{target}' before building"
    )]
    MissingStage2Compilation { target: String },

    #[cfg(feature = "acacia-rendering")]
    #[error(transparent)]
    MergeLibrary(#[from] acacia_shader::ShaderLibraryError),

    #[cfg(feature = "acacia-rendering")]
    #[error(transparent)]
    EncodeLibrary(#[from] acacia_shader::ShaderLibraryCodecError),

    #[error("{}", format_compiled_failures(failures))]
    CompiledOutputsFailed { failures: Vec<CompiledShaderFailure> },

    #[error("compiled shader output {asset_id} is missing from import store")]
    MissingCompiledShaderOutput { asset_id: AssetId },

    #[cfg(feature = "acacia-rendering")]
    #[error("compiled shader output {asset_id} failed to decode: {source}")]
    DecodeCompiledShader {
        asset_id: AssetId,
        #[source]
        source: acacia_shader::ShaderCodecError,
    },

    #[cfg(feature = "acacia-rendering")]
    #[error("compiled material shader {asset_id} failed to decode: {source}")]
    DecodeCompiledMaterialShader {
        asset_id: AssetId,
        #[source]
        source: acacia_binary::ValueError,
    },

    #[error(
        "project shader '{shader}' ('{path}') contains compute entry points \
         but the project does not enable the 'acacia-compute' engine package"
    )]
    ComputeRequiresPackage { shader: String, path: String },

    #[error("import target '{target}' has no compiled project shader library")]
    MissingProjectShaderLibrary { target: String },

    #[cfg(feature = "acacia-rendering")]
    #[error("failed to decode compiled project shader library: {0}")]
    DecodeProjectShaderLibrary(#[source] acacia_shader::ShaderLibraryCodecError),
}

fn format_compiled_failures(failures: &[CompiledShaderFailure]) -> String {
    if failures.len() == 1 {
        let failure = &failures[0];
        if failure.message.contains(&failure.path) {
            return format!("shader library build failed: {}", failure.message);
        }
        return format!("shader library build failed: {}: {}", failure.path, failure.message);
    }
    let mut output = format!(
        "project shader and material compilation failed ({} errors):",
        failures.len()
    );
    for failure in failures {
        use std::fmt::Write as _;
        if failure.message.contains(&failure.path) {
            let _ = write!(&mut output, "\n  - {}", failure.message);
        } else {
            let _ = write!(&mut output, "\n  - {}: {}", failure.path, failure.message);
        }
    }
    output
}
