use acacia_project::manifest::BuildHostKind;

use crate::error::BuildError;
use crate::platform::TargetPlatform;

use super::context::{BuildContext, OwnedHostSelection};

pub(super) fn validate_host_build_config(ctx: &BuildContext) -> Result<(), BuildError> {
    validate_host_build_config_parts(ctx.target, &ctx.host_selection)
}

pub(super) fn validate_host_build_config_parts(
    target: TargetPlatform,
    selection: &OwnedHostSelection,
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
        return Err(BuildError::NoStdHostShapeUnavailable);
    }

    Ok(())
}
