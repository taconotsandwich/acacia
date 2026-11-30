//! The shader groups engine packages declare for player shader bakes.
//!
//! A group names a slice of authored shader variant sets and the engine
//! packages that must be enabled for a player bake to include it.

#![forbid(unsafe_code)]

#[cfg(test)]
mod tests;

use acacia_shader::ShaderVariantSet;

pub type CrateRegistry = (&'static str, &'static [ShaderVariantSet]);

#[derive(Default)]
pub struct ShaderRegistry {
    pub registries: Vec<CrateRegistry>,
    pub groups: Vec<ShaderGroup>,
}

/// Shader variant sets a player bake includes when its packages are enabled.
#[derive(Clone, Copy, Debug)]
pub struct ShaderGroup {
    /// The registry name the bake reports the group's sets under.
    pub name: &'static str,
    /// The engine packages that must be enabled: every clause requires at
    /// least one of its packages.
    pub requires: &'static [&'static [&'static str]],
    pub sets: &'static [ShaderVariantSet],
}

impl ShaderGroup {
    /// Whether every clause has one of its packages among the enabled ones.
    pub fn selected_by<S: AsRef<str>>(&self, enabled_packages: &[S]) -> bool {
        self.requires.iter().all(|clause| {
            clause.iter().any(|required| {
                enabled_packages
                    .iter()
                    .any(|enabled| enabled.as_ref() == *required)
            })
        })
    }
}
