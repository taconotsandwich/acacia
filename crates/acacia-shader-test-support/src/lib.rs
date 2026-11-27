#![forbid(unsafe_code)]

use std::collections::BTreeSet;

use acacia_shader::ShaderVariantSet;
use acacia_shader_groups::ShaderGroup;

pub mod corpus;
pub mod emission;
pub mod light_layout;
pub mod reachability;

pub fn registries(groups: &[ShaderGroup]) -> Vec<(&'static str, &'static [ShaderVariantSet])> {
    groups
        .iter()
        .map(|group| (group.name, group.sets))
        .collect()
}

pub fn selected_registries(
    groups: &[ShaderGroup],
    packages: &[&str],
) -> Vec<(&'static str, &'static [ShaderVariantSet])> {
    groups
        .iter()
        .filter(|group| group.selected_by(packages))
        .map(|group| (group.name, group.sets))
        .collect()
}

pub fn set_names(
    registries: &[(&'static str, &'static [ShaderVariantSet])],
) -> BTreeSet<&'static str> {
    registries
        .iter()
        .flat_map(|(_, sets)| sets.iter().map(|set| set.name))
        .collect()
}

pub fn variant_count(registries: &[(&'static str, &'static [ShaderVariantSet])]) -> usize {
    registries
        .iter()
        .flat_map(|(_, sets)| sets.iter())
        .map(|set| set.define_sets.len())
        .sum()
}

#[cfg(test)]
mod tests;
