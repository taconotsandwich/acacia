use std::process::Command;

use super::{BuildContext, BuildError, TargetPlatform};

pub(super) fn configure(ctx: &BuildContext, command: &mut Command) -> Result<(), BuildError> {
    if ctx.target == TargetPlatform::Windows
        && ctx.manifest.build.features.audio_asio
        && ctx.runtime_includes("acacia-audio")
    {
        acacia_project::toolchain::configure_asio(command, &ctx.resolved_target.triple)?;
    }
    Ok(())
}
