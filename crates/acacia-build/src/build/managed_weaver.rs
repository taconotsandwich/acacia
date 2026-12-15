use super::dotnet_command::build_project;
use super::{BuildError, workspace_root};

/// Build the Acacia IL weaver host tool so engine weaving has a binary to invoke.
///
/// The weaver is a standalone `dotnet` tool compiled in `Release` so the tool
/// binary is deterministic and matches the path `resolve_engine_paths` probes
/// first. A missing weaver csproj (e.g. an installed engine without the managed
/// source tree) is not an error here; `resolve_engine_paths` falls back to a
/// bundled `Acacia.Weaver.dll`.
pub(super) fn ensure_weaver_dll(ctx: &super::BuildContext) -> Result<(), BuildError> {
    let workspace = workspace_root();
    let csproj = workspace.join("dotnet/Acacia/Weaver/Acacia.Weaver.csproj");
    if !csproj.exists() {
        return Ok(());
    }

    build_project(ctx, &csproj, "Release", "the Acacia IL weaver", "Acacia IL weaver")
}
