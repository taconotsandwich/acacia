use acacia_loader::StartupWorldPaths;

use super::{BuildContext, BuildError, BuildOptions, BuildProfile, ManagedHostMode, TargetPlatform};
use crate::error::AssetBuildError;

pub(super) fn apply(ctx: &mut BuildContext, options: &BuildOptions) -> Result<Option<ManagedHostMode>, BuildError> {
    let mode = managed_mode(ctx.target, ctx.profile, options)?;
    if let Some(startup) = &options.startup_node_asset {
        StartupWorldPaths::new(startup).map_err(AssetBuildError::InvalidStartupWorld)?;
        ctx.manifest.build.startup_world = Some(startup.clone());
    }
    ctx.import_cache_retry = options.import_cache_retry;
    ctx.process_cancellation = options.cancellation.clone();
    ctx.frame_timing = options.overrides.frame_timing;
    if let Some(path) = &options.bundle_dir {
        let dir = if path.is_absolute() {
            path.clone()
        } else {
            ctx.project_dir.join(path)
        };
        ctx.paths = ctx.paths.clone().with_bundle_dir(dir);
    }
    Ok(mode)
}

fn managed_mode(
    target: TargetPlatform,
    profile: BuildProfile,
    options: &BuildOptions,
) -> Result<Option<ManagedHostMode>, BuildError> {
    let Some(aot) = options.aot else {
        return Ok(options.managed_mode);
    };
    if options.managed_mode.is_some() {
        return Err(crate::error::HostBuildError::AotAndManagedModeCombined.into());
    }
    if target.requires_nativeaot() {
        if !aot {
            return Err(crate::error::HostBuildError::TargetRequiresAot {
                target: target.package_token(),
            }
            .into());
        }
        return Ok(None);
    }
    if matches!(target, TargetPlatform::Web | TargetPlatform::Bare) || profile == BuildProfile::Dev {
        if aot {
            return Err(crate::error::HostBuildError::AotIncompatible {
                aot,
                target: target.package_token(),
                profile: profile.cargo_profile(),
            }
            .into());
        }
        return Ok(None);
    }
    Ok(Some(if aot {
        ManagedHostMode::NativeAot
    } else {
        ManagedHostMode::CoreClr
    }))
}

#[cfg(test)]
#[path = "../tests/build/profile_options.rs"]
mod tests;
