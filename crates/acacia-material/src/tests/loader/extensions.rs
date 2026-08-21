use super::*;

#[test]
fn clearcoat_defaults_absent_and_round_trips() {
    // V1 defines omitted clearcoat keys as coat-free: zero strength, no lobe
    // flag, and deferred routing.
    let mut ctx = LoadContext::new(AssetId::new());
    let pbr_default = PbrMaterialLoader.load(&bake(b""), &mut ctx).unwrap();
    assert_eq!(pbr_default.clearcoat, 0.0);
    assert_eq!(pbr_default.clearcoat_roughness, 0.0);
    assert!(pbr_default.clearcoat_texture.is_none());
    assert!(pbr_default.clearcoat_roughness_texture.is_none());
    assert!(pbr_default.clearcoat_normal_texture.is_none());
    assert_eq!(pbr_default.lobe_flags, 0);
    assert!(!pbr_default.has_extension_lobes());
    // A coat-free material keeps the deferred G-buffer routing.
    assert!(pbr_default
        .pass_info()
        .passes
        .contains(MaterialPassMask::GBUFFER));

    // Authoring the coat parses the emitter's keys verbatim and flips the
    // lobe flag, which promotes the opaque draw to the forward path.
    let toml = br#"
clearcoat = 0.8
clearcoat_roughness = 0.2
clearcoat_texture = "550e8400-e29b-41d4-a716-446655440010"
clearcoat_roughness_texture = "550e8400-e29b-41d4-a716-446655440011"
clearcoat_normal_texture = "550e8400-e29b-41d4-a716-446655440012"
"#;
    let mut ctx = LoadContext::new(AssetId::new());
    let mat = PbrMaterialLoader.load(&bake(toml), &mut ctx).unwrap();
    assert_eq!(mat.clearcoat, 0.8);
    assert_eq!(mat.clearcoat_roughness, 0.2);
    assert!(mat.clearcoat_texture.is_some());
    assert!(mat.clearcoat_roughness_texture.is_some());
    assert!(mat.clearcoat_normal_texture.is_some());
    assert_eq!(ctx.dependencies.len(), 3);
    assert_eq!(mat.lobe_flags, MATERIAL_FLAG_CLEARCOAT);
    assert!(mat.has_extension_lobes());
    assert!(mat
        .pass_info()
        .passes
        .contains(MaterialPassMask::FORWARD_PBR));
    assert!(!mat.pass_info().passes.contains(MaterialPassMask::GBUFFER));
}

#[test]
fn clearcoat_texture_alone_sets_lobe_flag() {
    // A coat strength texture with no scalar still uses clearcoat, so the
    // lobe flag (and forward routing) must engage.
    let toml = br#"
clearcoat_texture = "550e8400-e29b-41d4-a716-446655440010"
"#;
    let mut ctx = LoadContext::new(AssetId::new());
    let mat = PbrMaterialLoader.load(&bake(toml), &mut ctx).unwrap();
    assert_eq!(mat.clearcoat, 0.0);
    assert!(mat.clearcoat_texture.is_some());
    assert_eq!(mat.lobe_flags, MATERIAL_FLAG_CLEARCOAT);
}

#[test]
fn sheen_defaults_absent_and_round_trips() {
    // V1 defines omitted sheen keys as sheen-free: black tint, no lobe flag,
    // and deferred routing.
    let mut ctx = LoadContext::new(AssetId::new());
    let pbr_default = PbrMaterialLoader.load(&bake(b""), &mut ctx).unwrap();
    assert_eq!(pbr_default.sheen_color, [0.0, 0.0, 0.0]);
    assert_eq!(pbr_default.sheen_roughness, 0.0);
    assert!(pbr_default.sheen_color_texture.is_none());
    assert!(pbr_default.sheen_roughness_texture.is_none());
    assert_eq!(pbr_default.lobe_flags, 0);
    assert!(!pbr_default.has_extension_lobes());
    assert!(pbr_default
        .pass_info()
        .passes
        .contains(MaterialPassMask::GBUFFER));

    // Authoring sheen parses the emitter's keys verbatim and flips the sheen
    // lobe flag, which promotes the opaque draw to the forward path.
    let toml = br#"
sheen_color = [0.9, 0.4, 0.1]
sheen_roughness = 0.3
sheen_color_texture = "550e8400-e29b-41d4-a716-446655440020"
sheen_roughness_texture = "550e8400-e29b-41d4-a716-446655440021"
"#;
    let mut ctx = LoadContext::new(AssetId::new());
    let mat = PbrMaterialLoader.load(&bake(toml), &mut ctx).unwrap();
    assert_eq!(mat.sheen_color, [0.9, 0.4, 0.1]);
    assert_eq!(mat.sheen_roughness, 0.3);
    assert!(mat.sheen_color_texture.is_some());
    assert!(mat.sheen_roughness_texture.is_some());
    assert_eq!(ctx.dependencies.len(), 2);
    assert_eq!(mat.lobe_flags, MATERIAL_FLAG_SHEEN);
    assert!(mat.has_extension_lobes());
    assert!(mat
        .pass_info()
        .passes
        .contains(MaterialPassMask::FORWARD_PBR));
    assert!(!mat.pass_info().passes.contains(MaterialPassMask::GBUFFER));
}

#[test]
fn sheen_color_texture_alone_sets_lobe_flag() {
    // A sheen color texture with a black scalar tint still uses sheen, so the
    // lobe flag (and forward routing) must engage.
    let toml = br#"
sheen_color_texture = "550e8400-e29b-41d4-a716-446655440020"
"#;
    let mut ctx = LoadContext::new(AssetId::new());
    let mat = PbrMaterialLoader.load(&bake(toml), &mut ctx).unwrap();
    assert_eq!(mat.sheen_color, [0.0, 0.0, 0.0]);
    assert!(mat.sheen_color_texture.is_some());
    assert_eq!(mat.lobe_flags, MATERIAL_FLAG_SHEEN);
}

#[test]
fn sheen_and_clearcoat_coexist_in_lobe_flags() {
    // Both lobes authored together must OR their flags; the material routes
    // forward and both scalar blocks reach the uniforms.
    let toml = br#"
clearcoat = 0.5
sheen_color = [0.2, 0.2, 0.8]
sheen_roughness = 0.4
"#;
    let mut ctx = LoadContext::new(AssetId::new());
    let mat = PbrMaterialLoader.load(&bake(toml), &mut ctx).unwrap();
    assert_eq!(
        mat.lobe_flags,
        MATERIAL_FLAG_CLEARCOAT | MATERIAL_FLAG_SHEEN
    );
    assert!(mat
        .pass_info()
        .passes
        .contains(MaterialPassMask::FORWARD_PBR));
}

#[test]
fn specular_defaults_absent_and_round_trips() {
    // V1 defines omitted IOR/specular keys as neutral: IOR 1.5,
    // full-strength white specular, no lobe flag, and deferred routing.
    let mut ctx = LoadContext::new(AssetId::new());
    let pbr_default = PbrMaterialLoader.load(&bake(b""), &mut ctx).unwrap();
    assert_eq!(pbr_default.ior, 1.5);
    assert_eq!(pbr_default.specular, 1.0);
    assert_eq!(pbr_default.specular_color, [1.0, 1.0, 1.0]);
    assert!(pbr_default.specular_texture.is_none());
    assert_eq!(pbr_default.lobe_flags, 0);
    assert!(!pbr_default.has_extension_lobes());
    assert!(pbr_default
        .pass_info()
        .passes
        .contains(MaterialPassMask::GBUFFER));

    // Authoring the lobe parses the emitter's keys verbatim and flips the
    // specular flag, which promotes the opaque draw to the forward path.
    let toml = br#"
ior = 1.33
specular = 0.6
specular_color = [0.9, 0.8, 0.7]
specular_color_texture = "550e8400-e29b-41d4-a716-446655440030"
"#;
    let mut ctx = LoadContext::new(AssetId::new());
    let mat = PbrMaterialLoader.load(&bake(toml), &mut ctx).unwrap();
    assert_eq!(mat.ior, 1.33);
    assert_eq!(mat.specular, 0.6);
    assert_eq!(mat.specular_color, [0.9, 0.8, 0.7]);
    assert!(mat.specular_texture.is_some());
    assert_eq!(ctx.dependencies.len(), 1);
    assert_eq!(mat.lobe_flags, MATERIAL_FLAG_SPECULAR);
    assert!(mat.has_extension_lobes());
    assert!(mat
        .pass_info()
        .passes
        .contains(MaterialPassMask::FORWARD_PBR));
    assert!(!mat.pass_info().passes.contains(MaterialPassMask::GBUFFER));
}

#[test]
fn non_default_ior_alone_sets_specular_flag() {
    // IOR alone changes the base F0, so it must engage the specular lobe
    // (and forward routing) even with the strength/tint left neutral.
    let mut ctx = LoadContext::new(AssetId::new());
    let mat = PbrMaterialLoader
        .load(&bake(b"ior = 1.33"), &mut ctx)
        .unwrap();
    assert_eq!(mat.ior, 1.33);
    assert_eq!(mat.specular, 1.0);
    assert_eq!(mat.lobe_flags, MATERIAL_FLAG_SPECULAR);
}

#[test]
fn specular_texture_key_maps_to_combined_slot() {
    let strength_only = br#"
specular_texture = "550e8400-e29b-41d4-a716-446655440031"
"#;
    let mut ctx = LoadContext::new(AssetId::new());
    let mat = PbrMaterialLoader
        .load(&bake(strength_only), &mut ctx)
        .unwrap();
    assert!(mat.specular_texture.is_some());
    assert_eq!(ctx.dependencies.len(), 1);
    assert_eq!(mat.lobe_flags, MATERIAL_FLAG_SPECULAR);

    let combined = br#"
specular_texture = "550e8400-e29b-41d4-a716-446655440031"
specular_color_texture = "550e8400-e29b-41d4-a716-446655440031"
"#;
    let mut ctx = LoadContext::new(AssetId::new());
    let mat = PbrMaterialLoader.load(&bake(combined), &mut ctx).unwrap();
    let combined_id: AssetId = "550e8400-e29b-41d4-a716-446655440031".parse().unwrap();
    assert_eq!(mat.specular_texture.as_ref().unwrap().id(), combined_id);
    assert_eq!(ctx.dependencies, vec![combined_id]);
    assert_eq!(
        distinct_specular_texture_ids(Some(combined_id), Some(combined_id)),
        None
    );

    let distinct = br#"
specular_texture = "550e8400-e29b-41d4-a716-446655440031"
specular_color_texture = "550e8400-e29b-41d4-a716-446655440032"
"#;
    let mut ctx = LoadContext::new(AssetId::new());
    let mat = PbrMaterialLoader.load(&bake(distinct), &mut ctx).unwrap();
    assert!(mat.specular_texture.is_some());
    assert_eq!(ctx.dependencies.len(), 1);
    let factor_id: AssetId = "550e8400-e29b-41d4-a716-446655440031".parse().unwrap();
    let color_id: AssetId = "550e8400-e29b-41d4-a716-446655440032".parse().unwrap();
    assert_eq!(ctx.dependencies[0], color_id);
    assert_eq!(
        distinct_specular_texture_ids(Some(factor_id), Some(color_id)),
        Some((factor_id, color_id))
    );
}

#[test]
fn transmission_defaults_absent_and_round_trips() {
    // V1 defines omitted transmission/volume keys as solid: transmission 0,
    // thickness 0, white attenuation, distance 0 = infinity, no lobe flag,
    // and deferred routing.
    let mut ctx = LoadContext::new(AssetId::new());
    let pbr_default = PbrMaterialLoader.load(&bake(b""), &mut ctx).unwrap();
    assert_eq!(pbr_default.transmission, 0.0);
    assert!(pbr_default.transmission_texture.is_none());
    assert_eq!(pbr_default.thickness, 0.0);
    assert!(pbr_default.thickness_texture.is_none());
    assert_eq!(pbr_default.attenuation_color, [1.0, 1.0, 1.0]);
    assert_eq!(pbr_default.attenuation_distance, 0.0);
    assert_eq!(pbr_default.lobe_flags, 0);
    assert!(pbr_default
        .pass_info()
        .passes
        .contains(MaterialPassMask::GBUFFER));

    // Authoring the lobe parses the emitter's keys verbatim and flips the
    // transmission flag, which routes the opaque draw to the forward
    // transmissive pass (not GBUFFER, not TRANSPARENT).
    let toml = br#"
transmission = 0.9
transmission_texture = "550e8400-e29b-41d4-a716-446655440040"
thickness = 0.25
thickness_texture = "550e8400-e29b-41d4-a716-446655440041"
attenuation_color = [0.4, 0.9, 0.6]
attenuation_distance = 0.5
"#;
    let mut ctx = LoadContext::new(AssetId::new());
    let mat = PbrMaterialLoader.load(&bake(toml), &mut ctx).unwrap();
    assert_eq!(mat.transmission, 0.9);
    assert!(mat.transmission_texture.is_some());
    assert_eq!(mat.thickness, 0.25);
    assert!(mat.thickness_texture.is_some());
    assert_eq!(mat.attenuation_color, [0.4, 0.9, 0.6]);
    assert_eq!(mat.attenuation_distance, 0.5);
    assert_eq!(ctx.dependencies.len(), 2);
    assert_eq!(mat.lobe_flags, MATERIAL_FLAG_TRANSMISSION);
    assert!(mat
        .pass_info()
        .passes
        .contains(MaterialPassMask::FORWARD_TRANSMISSIVE));
    assert!(!mat.pass_info().passes.contains(MaterialPassMask::GBUFFER));
    assert!(!mat
        .pass_info()
        .passes
        .contains(MaterialPassMask::TRANSPARENT));
}

#[test]
fn transmission_texture_alone_sets_lobe_flag() {
    // A transmission texture with a zero scalar still uses transmission,
    // so the lobe flag (and transmissive routing) must engage.
    let toml = br#"
transmission_texture = "550e8400-e29b-41d4-a716-446655440040"
"#;
    let mut ctx = LoadContext::new(AssetId::new());
    let mat = PbrMaterialLoader.load(&bake(toml), &mut ctx).unwrap();
    assert_eq!(mat.transmission, 0.0);
    assert!(mat.transmission_texture.is_some());
    assert_eq!(mat.lobe_flags, MATERIAL_FLAG_TRANSMISSION);
}

#[test]
fn volume_keys_without_transmission_stay_deferred() {
    // Thickness/attenuation only shape how transmitted light travels;
    // without transmission there is no transmitted light, so volume keys
    // alone must not flip any lobe flag or leave the deferred path.
    let toml = br#"
thickness = 1.0
attenuation_color = [0.5, 0.5, 0.5]
attenuation_distance = 2.0
"#;
    let mut ctx = LoadContext::new(AssetId::new());
    let mat = PbrMaterialLoader.load(&bake(toml), &mut ctx).unwrap();
    assert_eq!(mat.thickness, 1.0);
    assert_eq!(mat.lobe_flags, 0);
    assert!(mat.pass_info().passes.contains(MaterialPassMask::GBUFFER));
}

#[test]
fn anisotropy_defaults_absent_and_round_trips() {
    // V1 defines omitted anisotropy keys as isotropic: strength 0, rotation 0,
    // no texture, no lobe flag, and deferred routing.
    let mut ctx = LoadContext::new(AssetId::new());
    let pbr_default = PbrMaterialLoader.load(&bake(b""), &mut ctx).unwrap();
    assert_eq!(pbr_default.anisotropy_strength, 0.0);
    assert_eq!(pbr_default.anisotropy_rotation, 0.0);
    assert!(pbr_default.anisotropy_texture.is_none());
    assert_eq!(pbr_default.lobe_flags, 0);
    assert!(pbr_default
        .pass_info()
        .passes
        .contains(MaterialPassMask::GBUFFER));

    // Authored anisotropy round-trips its contract keys and sets the
    // anisotropy lobe flag, routing the opaque draw to the forward path.
    let toml = br#"
anisotropy_strength = 0.75
anisotropy_rotation = 1.2
anisotropy_texture = "550e8400-e29b-41d4-a716-446655440050"
"#;
    let mut ctx = LoadContext::new(AssetId::new());
    let mat = PbrMaterialLoader.load(&bake(toml), &mut ctx).unwrap();
    assert_eq!(mat.anisotropy_strength, 0.75);
    assert_eq!(mat.anisotropy_rotation, 1.2);
    assert!(mat.anisotropy_texture.is_some());
    assert_eq!(mat.lobe_flags, MATERIAL_FLAG_ANISOTROPY);
    assert!(mat
        .pass_info()
        .passes
        .contains(MaterialPassMask::FORWARD_PBR));
    assert!(!mat.pass_info().passes.contains(MaterialPassMask::GBUFFER));
}

#[test]
fn anisotropy_strength_clamps_to_signed_unit_range() {
    // The Filament/glTF strength is in [-1, 1]; the sign selects the
    // stretch axis. Out-of-range authored values clamp rather than reject.
    let toml = br#"
anisotropy_strength = -2.5
"#;
    let mut ctx = LoadContext::new(AssetId::new());
    let mat = PbrMaterialLoader.load(&bake(toml), &mut ctx).unwrap();
    assert_eq!(mat.anisotropy_strength, -1.0);
    assert_eq!(mat.lobe_flags, MATERIAL_FLAG_ANISOTROPY);
}

#[test]
fn anisotropy_texture_alone_sets_lobe_flag() {
    // A direction/strength texture with a zero scalar still uses
    // anisotropy (the texture's B channel drives strength per texel), so
    // the lobe flag and forward routing must engage.
    let toml = br#"
anisotropy_texture = "550e8400-e29b-41d4-a716-446655440050"
"#;
    let mut ctx = LoadContext::new(AssetId::new());
    let mat = PbrMaterialLoader.load(&bake(toml), &mut ctx).unwrap();
    assert_eq!(mat.anisotropy_strength, 0.0);
    assert!(mat.anisotropy_texture.is_some());
    assert_eq!(mat.lobe_flags, MATERIAL_FLAG_ANISOTROPY);
}

#[test]
fn anisotropy_rotation_alone_stays_isotropic() {
    // A rotation with no strength and no texture does not stretch an
    // isotropic highlight, so it must not flip the lobe flag or leave the
    // deferred path. The rotation value still round-trips for the case
    // where a later edit adds strength.
    let toml = br#"
anisotropy_rotation = 0.9
"#;
    let mut ctx = LoadContext::new(AssetId::new());
    let mat = PbrMaterialLoader.load(&bake(toml), &mut ctx).unwrap();
    assert_eq!(mat.anisotropy_rotation, 0.9);
    assert_eq!(mat.anisotropy_strength, 0.0);
    assert!(mat.anisotropy_texture.is_none());
    assert_eq!(mat.lobe_flags, 0);
    assert!(mat.pass_info().passes.contains(MaterialPassMask::GBUFFER));
}
