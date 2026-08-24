use acacia_project::manifest::BuildHostKind;

use crate::error::BuildError;
use crate::platform::TargetPlatform;

use super::context::{BuildContext, OwnedHostSelection};
use super::no_std_host::NoStdHostShape;

pub(super) fn validate_host_build_config(
    ctx: &BuildContext,
    managed_mode_override: bool,
) -> Result<(), BuildError> {
    validate_host_build_config_parts(
        ctx.target,
        &ctx.host_selection,
        ctx.is_server(),
        managed_mode_override,
    )
}

pub(super) fn validate_host_build_config_parts(
    target: TargetPlatform,
    selection: &OwnedHostSelection,
    server: bool,
    managed_mode_override: bool,
) -> Result<(), BuildError> {
    if let Some((name, profile)) = selection.profile() {
        if profile.heap_bytes == Some(0) {
            return Err(BuildError::ZeroHostHeap {
                profile: name.to_string(),
            });
        }
    }

    let kind = selection
        .profile()
        .map_or(BuildHostKind::Std, |(_, profile)| profile.kind);
    if target == TargetPlatform::Bare && kind != BuildHostKind::NoStd {
        return Err(BuildError::BareRequiresNoStdProfile);
    }
    if kind == BuildHostKind::NoStd {
        let (profile_name, _) = selection
            .profile()
            .expect("a selected no_std kind belongs to a named profile");
        if NoStdHostShape::for_target(target).is_none() {
            return Err(BuildError::NoStdTargetRequiresStd {
                profile: profile_name.to_string(),
                target: target.package_token().to_string(),
            });
        }
        if target == TargetPlatform::Bare {
            return Err(BuildError::BareHostPending);
        }
        if server {
            return Err(BuildError::NoStdServer);
        }
        if managed_mode_override {
            return Err(BuildError::NoStdManagedMode);
        }
    }

    Ok(())
}
