use super::*;

#[test]
fn terrain_texture_layout_matches_forward_stage_budget() {
    let entries = texture_entries();
    assert_eq!(
        entries.iter().find(|entry| entry.binding == 9).unwrap().visibility,
        ShaderStages::VERTEX
    );
    assert_eq!(terrain_fragment_texture_count(), 4);
    let vertex_textures = entries
        .iter()
        .filter(|entry| {
            entry.visibility.contains(ShaderStages::VERTEX) && matches!(entry.ty, BindingType::Texture { .. })
        })
        .count();
    assert_eq!(vertex_textures, 2);
    assert_eq!(
        acacia_material::LightingVariant::choose(true, 16, terrain_fragment_texture_count(), false, false),
        acacia_material::LightingVariant::Shadowed
    );
    assert_eq!(
        acacia_material::LightingVariant::choose(true, 16, terrain_fragment_texture_count(), false, true),
        acacia_material::LightingVariant::ShadowedCookies
    );
}
