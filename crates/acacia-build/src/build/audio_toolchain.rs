use std::process::Command;

use super::{BuildContext, CliError, TargetPlatform};

pub(super) fn configure(ctx: &BuildContext, command: &mut Command) -> Result<(), CliError> {
    if ctx.target == TargetPlatform::Windows
        && ctx.manifest.build.features.audio_asio
        && !ctx.is_server()
        && ctx.engine_packages.contains("acacia-audio")
    {
        acacia_project::toolchain::configure_asio(command, &ctx.resolved_target.triple)?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "../tests/build/audio_toolchain.rs"]
mod tests;
