use std::path::PathBuf;
use std::process::ExitStatus;

use acacia_scripting_build::DotnetSdkError;

/// Managed C# build, publish, weaver metadata, SDK preparation, and package script failures.
#[derive(Debug, thiserror::Error)]
pub enum ManagedBuildError {
    #[error(
        "package script exports require one entry C# project under assets/scripts/csharp so the runtime has a \
         single managed bootstrap"
    )]
    PackageScriptExportsRequireEntryProject,

    #[error("{label} build did not produce {}", path.display())]
    MissingBuildOutput { label: &'static str, path: PathBuf },

    #[error("Acacia.Weaver.dll is required for shipped metadata extraction")]
    WeaverRequired,

    #[error("{label} build failed (exit {:?}).\nstdout:\n{stdout}\nstderr:\n{stderr}", status.code())]
    DotnetCommandNonZeroExit {
        label: String,
        status: ExitStatus,
        stdout: String,
        stderr: String,
    },

    #[error("dotnet build failed: stdout: {stdout}\nstderr: {stderr}")]
    DotnetBuildNonZeroExit {
        status: ExitStatus,
        stdout: String,
        stderr: String,
    },

    #[error("record pinned hostfxr for {}: {source}", runtime_config.display())]
    RecordHostfxrMarker {
        runtime_config: PathBuf,
        #[source]
        source: DotnetSdkError,
    },

    #[error("dotnet publish (self-contained CoreCLR) failed: stdout: {stdout}\nstderr: {stderr}")]
    CoreClrPublishNonZeroExit {
        status: ExitStatus,
        stdout: String,
        stderr: String,
    },

    #[error("managed project has no owning directory: {}", csproj.display())]
    ProjectMissingOwningDir { csproj: PathBuf },

    #[error("Acacia.Weaver metadata tool was not found at {}", path.display())]
    WeaverNotFound { path: PathBuf },

    #[error("Acacia.Weaver metadata extraction failed: stdout: {stdout}\nstderr: {stderr}")]
    WeaverNonZeroExit {
        status: ExitStatus,
        stdout: String,
        stderr: String,
    },

    #[error(transparent)]
    MetadataAssemblyList(acacia_scripting_build::MetadataAssemblyListError),

    #[error(
        "the project's managed importers need the Acacia.Editor.dll of the managed tool source beside {}",
        engine.display()
    )]
    ImporterEditorAssemblyNotFound { engine: PathBuf },

    #[error("pin the project's managed importers: {0}")]
    PinManagedImporters(#[source] acacia_import::ManagedImporterPinError),

    #[error("Acacia.Weaver metadata extraction did not produce {}", path.display())]
    MissingWeaverOutput { path: PathBuf },

    #[error("web target does not support package script exports yet: package '{package}'")]
    WebPackageScriptExportsUnsupported { package: String },

    #[error("failed to resolve current directory for MSBuild path {}: {source}", path.display())]
    ResolveMsBuildCurrentDir {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("installed bundle is missing Acacia.Engine.dll in {}", dir.display())]
    BundleMissingEngineDll { dir: PathBuf },

    #[error("ACACIA_ENGINE_DIR names {}, which holds no Acacia.Engine.dll", dir.display())]
    EngineDirMissingEngineDll { dir: PathBuf },

    #[error("prebuilt managed test assembly {} was not found", path.display())]
    TestAssemblyNotFound { path: PathBuf },

    #[error("Acacia.Engine.dll not found; install Acacia or set ACACIA_ENGINE_DIR")]
    EngineDllNotFound,

    #[error(
        "the '{package}' engine package is disabled, but C# script sources were found under {dir}.\n\
         A package-off build compiles a scripting-stripped runtime with no managed host, so the C# project \
         would be ignored and never loaded.\nFix one of:\n  \
         - re-enable scripting: add '{package}' to [engine.packages] enabled in the project manifest, or\n  \
         - go pure-Rust: remove the C# project sources under {dir}",
        dir = dir.display()
    )]
    ScriptingPackageDisabledWithSources { package: &'static str, dir: PathBuf },
}
