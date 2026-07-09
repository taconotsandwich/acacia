use super::{workspace_root, CliError};

/// Build the Acacia IL weaver host tool so the weave target injected into the
/// game's `Directory.Build.props` has a binary to invoke.
///
/// The weaver is a standalone `dotnet` tool (mirroring `Acacia.FieldScanner` and
/// the source generator): the Rust build compiles it once from the in-repo
/// managed tree and the generated MSBuild target references the built
/// `Acacia.Weaver.dll` by absolute path. The build is incremental (~1s when up to
/// date). Built in `Release` so the tool binary is deterministic and matches the
/// path `resolve_engine_paths` probes first.
///
/// A missing weaver csproj (e.g. an installed engine without the managed source
/// tree) is not an error here; `resolve_engine_paths` falls back to a bundled
/// `Acacia.Weaver.dll` and, if none is found, omits the weave target with a
/// warning rather than failing the build.
pub(super) fn ensure_weaver_dll() -> Result<(), CliError> {
    let csproj = workspace_root().join("dotnet/Acacia/Weaver/Acacia.Weaver.csproj");
    if !csproj.exists() {
        return Ok(());
    }

    let output = std::process::Command::new("dotnet")
        .arg("build")
        .arg(&csproj)
        .arg("-c")
        .arg("Release")
        .arg("--nologo")
        .arg("-v")
        .arg("quiet")
        .output()
        .map_err(|err| {
            CliError::Other(format!(
                "failed to invoke `dotnet build` for the Acacia IL weaver: {err}"
            ))
        })?;

    if !output.status.success() {
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(CliError::Other(format!(
            "Acacia IL weaver build failed (exit {:?}).\nstdout:\n{}\nstderr:\n{}",
            output.status.code(),
            stdout,
            stderr,
        )));
    }

    Ok(())
}
