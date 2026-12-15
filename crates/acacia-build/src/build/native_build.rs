use acacia_project::native_build::{
    NativeBuildContext, has_applicable_native_steps, resolve_apple_sdk_path, run_native_build_steps,
};
use acacia_project::platform::default_min_os_version;

use crate::platform::TargetPlatform;

use super::{BuildContext, BuildError, runtime_toolchain};

/// Build the environment context passed to `[build.native.<id>]` commands for `ctx`.
pub(super) fn native_build_context_for_build(ctx: &BuildContext) -> Result<NativeBuildContext, BuildError> {
    let target = ctx.target.package_token().to_string();
    let apple_sdk = resolve_apple_sdk_path(&target)?;
    let android_toolchain = if ctx.target == TargetPlatform::Android {
        Some(runtime_toolchain::resolve_android_native_toolchain()?)
    } else {
        None
    };
    Ok(NativeBuildContext {
        min_os_version: default_min_os_version(&target).map(str::to_string),
        target,
        profile: ctx.profile.cargo_profile().to_string(),
        target_triple: ctx.rust_target().to_string(),
        architecture: ctx.architecture().to_string(),
        apple_sdk,
        android_toolchain,
    })
}

/// Run every `[build.native.<id>]` step targeting `ctx.target`.
pub(super) fn step_run_native_build_steps(ctx: &BuildContext) -> Result<(), BuildError> {
    let _span = tracing::info_span!(
        target: "acacia::build",
        "step_run_native_build_steps",
        target = ctx.target.as_str(),
    )
    .entered();

    if !has_applicable_native_steps(&ctx.manifest.build.native, ctx.target.package_token()) {
        return Ok(());
    }

    let native_ctx = native_build_context_for_build(ctx)?;
    run_native_build_steps(
        &ctx.project_dir,
        &ctx.manifest.build.native,
        &native_ctx,
        ctx.process_deadline,
        &|| ctx.is_canceled(),
    )?;
    Ok(())
}
