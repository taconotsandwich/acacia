use super::{BuildContext, BuildOptions, BuildProfile, CliError, ManagedHostMode, TargetPlatform};

pub(super) fn apply(ctx: &mut BuildContext, options: &BuildOptions) -> Result<Option<ManagedHostMode>, CliError> {
    let mode = managed_mode(ctx.target, ctx.profile, options)?;
    if let Some(startup) = &options.startup_node_asset {
        super::runtime_manifest::validated_startup_world_path(startup)?;
        ctx.manifest.build.startup_world = Some(startup.clone());
    }
    ctx.import_cache_retry = options.import_cache_retry;
    ctx.bundle_dir = options.bundle_dir.as_ref().map(|path| {
        if path.is_absolute() {
            path.clone()
        } else {
            ctx.project_dir.join(path)
        }
    });
    Ok(mode)
}

fn managed_mode(
    target: TargetPlatform,
    profile: BuildProfile,
    options: &BuildOptions,
) -> Result<Option<ManagedHostMode>, CliError> {
    let Some(aot) = options.aot else {
        return Ok(options.managed_mode);
    };
    if options.managed_mode.is_some() {
        return Err(CliError::Other(
            "AOT and managed-mode choices cannot be combined".into(),
        ));
    }
    if target.requires_nativeaot() {
        if !aot {
            return Err(CliError::Other(format!(
                "Target '{}' requires AOT; it cannot be disabled",
                target.package_token(),
            )));
        }
        return Ok(None);
    }
    if matches!(target, TargetPlatform::Web | TargetPlatform::Bare) || profile == BuildProfile::Dev {
        if aot {
            return Err(CliError::Other(format!(
                "AOT {aot} is incompatible with target '{}' and profile '{}'",
                target.package_token(),
                profile.cargo_profile(),
            )));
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
