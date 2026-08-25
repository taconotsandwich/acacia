use acacia_project::manifest::HostSelection;

use crate::error::BuildError;

use super::TargetPlatform;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedBuildTarget {
    pub platform: TargetPlatform,
    pub triple: String,
    pub architecture: String,
}

impl ResolvedBuildTarget {
    pub fn resolve(
        platform: TargetPlatform,
        selection: &HostSelection<'_>,
    ) -> Result<Self, BuildError> {
        if let Some(triple) = platform.fixed_rust_target() {
            return Ok(Self {
                platform,
                triple: triple.to_string(),
                architecture: platform
                    .fixed_architecture()
                    .expect("fixed Rust targets have a fixed architecture")
                    .to_string(),
            });
        }

        let HostSelection::Profile(name, profile) = selection else {
            return Err(bare_profile_required());
        };
        if !profile.kind.is_no_std() {
            return Err(bare_profile_required());
        }
        let Some(triple) = profile.target.as_deref() else {
            return Err(bare_profile_required());
        };
        let architecture = triple
            .split('-')
            .next()
            .filter(|component| !component.is_empty())
            .ok_or_else(bare_profile_required)?;
        if !triple
            .split('-')
            .skip(1)
            .take(2)
            .any(|component| component == "none")
        {
            return Err(BuildError::NonBareMetalTriple {
                profile: name.to_string(),
                triple: triple.to_string(),
            });
        }

        Ok(Self {
            platform,
            triple: triple.to_string(),
            architecture: architecture.to_string(),
        })
    }
}

fn bare_profile_required() -> BuildError {
    BuildError::BareProfileRequired
}

#[cfg(test)]
#[path = "../tests/platform/resolved_target.rs"]
mod tests;
