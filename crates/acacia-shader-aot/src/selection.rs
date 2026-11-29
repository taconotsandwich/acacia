use acacia_shader_groups::{CrateRegistry, ShaderGroup};

/// Select the immutable shader registries reachable from a resolved engine-package set.
pub fn player_shader_registries<S: AsRef<str>>(
    groups: &[ShaderGroup],
    enabled_packages: &[S],
) -> Vec<CrateRegistry> {
    groups
        .iter()
        .filter(|group| group.selected_by(enabled_packages))
        .map(|group| (group.name, group.sets))
        .collect()
}
