use acacia_paths::ManagedToolSource;

use super::BuildError;
use super::dotnet_command::build_project;

/// Build the Acacia IL weaver host tool so engine weaving has a binary to invoke.
///
/// Only a checkout builds it, in `Release`, the output the build's
/// [`ManagedToolSource`] reads first. `ACACIA_ENGINE_DIR` and an install
/// ship a prebuilt weaver, so nothing is built and nothing is written into
/// the install, its engine snapshot or a checkout.
pub(super) fn ensure_weaver_dll(ctx: &super::BuildContext) -> Result<(), BuildError> {
    if ctx.managed_tool_source != ManagedToolSource::Checkout {
        return Ok(());
    }
    let csproj = ctx.engine_source_root.join("dotnet/Acacia/Weaver/Acacia.Weaver.csproj");
    build_project(ctx, &csproj, "Release", "the Acacia IL weaver", "Acacia IL weaver")
}
