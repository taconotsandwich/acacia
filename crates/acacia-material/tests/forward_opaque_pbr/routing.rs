use super::*;

// ---------------------------------------------------------------------------

#[test]
fn plain_opaque_pbr_routes_to_gbuffer() {
    let info = PbrMaterial::default().pass_info();
    assert!(info.passes.contains(MaterialPassMask::GBUFFER));
    assert!(!info.passes.contains(MaterialPassMask::FORWARD_PBR));
    assert!(!info.passes.contains(MaterialPassMask::TRANSPARENT));
    assert!(info.passes.contains(MaterialPassMask::DEPTH));
    assert!(info.passes.contains(MaterialPassMask::SHADOW));
}

#[test]
fn every_lobe_flag_routes_opaque_pbr_to_forward() {
    // TRANSMISSION is absent here on purpose: since B7 it routes to its own
    // FORWARD_TRANSMISSIVE pass (covered below), not FORWARD_PBR.
    for lobe in [
        MATERIAL_FLAG_CLEARCOAT,
        MATERIAL_FLAG_SHEEN,
        MATERIAL_FLAG_SPECULAR,
        MATERIAL_FLAG_ANISOTROPY,
    ] {
        let material = PbrMaterial {
            lobe_flags: lobe,
            ..Default::default()
        };
        assert!(material.has_extension_lobes());
        let info = material.pass_info();
        assert!(
            info.passes.contains(MaterialPassMask::FORWARD_PBR),
            "lobe bit {lobe:#x} must route to FORWARD_PBR"
        );
        assert!(
            !info.passes.contains(MaterialPassMask::GBUFFER),
            "lobe bit {lobe:#x} must not route to the deferred GBUFFER"
        );
        assert!(
            !info.passes.contains(MaterialPassMask::FORWARD_TRANSMISSIVE),
            "lobe bit {lobe:#x} must not route to FORWARD_TRANSMISSIVE"
        );
        // Depth/shadow participation is unchanged: the material is still opaque.
        assert!(info.passes.contains(MaterialPassMask::DEPTH));
        assert!(info.passes.contains(MaterialPassMask::SHADOW));
    }
}

/// The transmission lobe wins the routing: even combined with other lobes, an
/// opaque transmissive PBR material goes to FORWARD_TRANSMISSIVE (where all of
/// its lobes shade), never FORWARD_PBR or GBUFFER, while keeping the opaque
/// depth semantics (DEPTH + SHADOW) that TRANSPARENT would drop.
#[test]
fn transmission_routes_to_forward_transmissive_and_wins_over_lobes() {
    for lobe_flags in [
        MATERIAL_FLAG_TRANSMISSION,
        MATERIAL_FLAG_TRANSMISSION | MATERIAL_FLAG_CLEARCOAT,
        MATERIAL_FLAG_TRANSMISSION | MATERIAL_FLAG_SHEEN | MATERIAL_FLAG_SPECULAR,
    ] {
        let material = PbrMaterial {
            lobe_flags,
            ..Default::default()
        };
        assert!(material.has_extension_lobes());
        let info = material.pass_info();
        assert!(
            info.passes.contains(MaterialPassMask::FORWARD_TRANSMISSIVE),
            "flags {lobe_flags:#x} must route to FORWARD_TRANSMISSIVE"
        );
        assert!(!info.passes.contains(MaterialPassMask::FORWARD_PBR));
        assert!(!info.passes.contains(MaterialPassMask::GBUFFER));
        assert!(!info.passes.contains(MaterialPassMask::TRANSPARENT));
        // Transmission is glass, not alpha blending: opaque depth semantics.
        assert!(info.passes.contains(MaterialPassMask::DEPTH));
        assert!(info.passes.contains(MaterialPassMask::SHADOW));
    }
}

/// A transparent (alpha-blend) PBR material stays on TRANSPARENT even with the
/// transmission flag: alpha blending already composites it in the transparent
/// pass, and the snapshot pass never sees it.
#[test]
fn transparent_transmission_stays_transparent() {
    let material = PbrMaterial {
        alpha_mode: AlphaMode::Blend,
        lobe_flags: MATERIAL_FLAG_TRANSMISSION,
        ..Default::default()
    };
    let info = material.pass_info();
    assert!(info.passes.contains(MaterialPassMask::TRANSPARENT));
    assert!(!info.passes.contains(MaterialPassMask::FORWARD_TRANSMISSIVE));
}

#[test]
fn transparent_pbr_with_lobes_stays_transparent() {
    let material = PbrMaterial {
        alpha_mode: AlphaMode::Blend,
        lobe_flags: MATERIAL_FLAG_CLEARCOAT | MATERIAL_FLAG_SHEEN,
        ..Default::default()
    };
    let info = material.pass_info();
    assert!(info.passes.contains(MaterialPassMask::TRANSPARENT));
    assert!(!info.passes.contains(MaterialPassMask::FORWARD_PBR));
    assert!(!info.passes.contains(MaterialPassMask::GBUFFER));
}

#[test]
fn lobe_flags_reach_the_material_flags_uniform_word() {
    let material = PbrMaterial {
        double_sided: true,
        lobe_flags: MATERIAL_FLAG_SPECULAR,
        ..Default::default()
    };
    let uniforms = material.to_uniforms();
    assert_ne!(uniforms.texture_flags[1] & MATERIAL_FLAG_SPECULAR, 0);
    // Bit 0 (double-sided) coexists with the lobe bits.
    assert_ne!(uniforms.texture_flags[1] & 1, 0);
}

/// The lobe block (bytes 96..176) for a default material carries the
/// physically-neutral KHR defaults (specular 1.0 / white, ior 1.5, attenuation
/// white) and zeros everywhere else. The deferred shader (`fs_main`) never
/// reads past `texture_flags`, and every lobe shader branch is gated on a
/// `texture_flags.y` bit that a default material leaves clear, so these
/// values never influence shading until a lobe is authored. Neutral (rather
/// than zero) matters: a zero ior would make `f0_from_ior` return 1.0 and
/// mirror every specular-flagged surface.
#[test]
fn lobe_block_carries_neutral_defaults() {
    let uniforms = PbrMaterial::default().to_uniforms();
    let bytes = bytemuck::bytes_of(&uniforms);
    assert_eq!(bytes.len(), 176);
    // No lobe flags set: every shader branch that reads the block is off.
    assert_eq!(uniforms.texture_flags[1], 0);
    // Clearcoat / anisotropy / sheen rest at zero.
    assert_eq!(uniforms.clearcoat_factor, 0.0);
    assert_eq!(uniforms.clearcoat_roughness, 0.0);
    assert_eq!(uniforms.anisotropy_strength, 0.0);
    assert_eq!(uniforms.anisotropy_rotation, 0.0);
    assert_eq!(uniforms.sheen_color, [0.0; 3]);
    assert_eq!(uniforms.sheen_roughness, 0.0);
    // Specular / ior / volume rest at their physically-neutral spec defaults.
    assert_eq!(uniforms.specular_color, [1.0; 3]);
    assert_eq!(uniforms.specular_factor, 1.0);
    assert_eq!(uniforms.ior, 1.5);
    assert_eq!(uniforms.attenuation_color, [1.0; 3]);
    // 0.0 is the serialized form of the spec's +infinity default (no absorption).
    assert_eq!(uniforms.attenuation_distance, 0.0);
    assert_eq!(uniforms.transmission_factor, 0.0);
    assert_eq!(uniforms.thickness, 0.0);
}

/// Routing + uniform packing for an authored clearcoat material: the opaque
/// draw promotes to FORWARD_PBR, the CLEARCOAT flag reaches the material_flags
/// word, and the coat scalars land in the reserved lobe block.
#[test]
fn clearcoat_material_routes_forward_and_fills_uniforms() {
    let material = PbrMaterial {
        clearcoat: 0.8,
        clearcoat_roughness: 0.2,
        lobe_flags: MATERIAL_FLAG_CLEARCOAT,
        ..Default::default()
    };
    let info = material.pass_info();
    assert!(info.passes.contains(MaterialPassMask::FORWARD_PBR));
    assert!(!info.passes.contains(MaterialPassMask::GBUFFER));

    let uniforms = material.to_uniforms();
    assert_ne!(uniforms.texture_flags[1] & MATERIAL_FLAG_CLEARCOAT, 0);
    assert_eq!(uniforms.clearcoat_factor, 0.8);
    assert_eq!(uniforms.clearcoat_roughness, 0.2);
}

/// A coat-free material (clearcoat 0, no lobe flag) keeps the deferred
/// G-buffer route with the clearcoat fields at rest and the lobe-flag word
/// clear, so the deferred output is byte-compatible with the pre-clearcoat
/// renderer (`fs_main` never reads the lobe block).
#[test]
fn clearcoat_zero_material_stays_deferred_byte_compatible() {
    let material = PbrMaterial {
        clearcoat: 0.0,
        lobe_flags: 0,
        ..Default::default()
    };
    let info = material.pass_info();
    assert!(info.passes.contains(MaterialPassMask::GBUFFER));
    assert!(!info.passes.contains(MaterialPassMask::FORWARD_PBR));
    let uniforms = material.to_uniforms();
    assert_eq!(uniforms.texture_flags[1], 0);
    assert_eq!(uniforms.clearcoat_factor, 0.0);
    assert_eq!(uniforms.clearcoat_roughness, 0.0);
}

/// Routing + uniform packing for an authored sheen material: the opaque draw
/// promotes to FORWARD_PBR, the SHEEN flag reaches the material_flags word, and
/// the sheen scalars (tint RGB + roughness) land in the reserved lobe block.
#[test]
fn sheen_material_routes_forward_and_fills_uniforms() {
    let material = PbrMaterial {
        sheen_color: [0.9, 0.4, 0.1],
        sheen_roughness: 0.3,
        lobe_flags: MATERIAL_FLAG_SHEEN,
        ..Default::default()
    };
    let info = material.pass_info();
    assert!(info.passes.contains(MaterialPassMask::FORWARD_PBR));
    assert!(!info.passes.contains(MaterialPassMask::GBUFFER));

    let uniforms = material.to_uniforms();
    assert_ne!(uniforms.texture_flags[1] & MATERIAL_FLAG_SHEEN, 0);
    assert_eq!(uniforms.sheen_color, [0.9, 0.4, 0.1]);
    assert_eq!(uniforms.sheen_roughness, 0.3);
}

/// A sheen-free material (black tint, no lobe flag) keeps the deferred G-buffer
/// route with the sheen fields at rest and the lobe-flag word clear, so the
/// deferred output is byte-compatible with the pre-sheen renderer (`fs_main`
/// never reads the lobe block).
#[test]
fn sheen_free_material_stays_deferred_byte_compatible() {
    let material = PbrMaterial {
        sheen_color: [0.0, 0.0, 0.0],
        lobe_flags: 0,
        ..Default::default()
    };
    let info = material.pass_info();
    assert!(info.passes.contains(MaterialPassMask::GBUFFER));
    assert!(!info.passes.contains(MaterialPassMask::FORWARD_PBR));
    let uniforms = material.to_uniforms();
    assert_eq!(uniforms.texture_flags[1], 0);
    assert_eq!(uniforms.sheen_color, [0.0; 3]);
    assert_eq!(uniforms.sheen_roughness, 0.0);
}

/// Routing + uniform packing for an authored anisotropy material: the opaque
/// draw promotes to FORWARD_PBR, the ANISOTROPY flag reaches the material_flags
/// word, and the strength + rotation scalars land in the lobe block (filling
/// the pair reserved by the earlier lobe commits).
#[test]
fn anisotropy_material_routes_forward_and_fills_uniforms() {
    let material = PbrMaterial {
        anisotropy_strength: 0.6,
        anisotropy_rotation: 1.25,
        lobe_flags: MATERIAL_FLAG_ANISOTROPY,
        ..Default::default()
    };
    let info = material.pass_info();
    assert!(info.passes.contains(MaterialPassMask::FORWARD_PBR));
    assert!(!info.passes.contains(MaterialPassMask::GBUFFER));

    let uniforms = material.to_uniforms();
    assert_ne!(uniforms.texture_flags[1] & MATERIAL_FLAG_ANISOTROPY, 0);
    assert_eq!(uniforms.anisotropy_strength, 0.6);
    assert_eq!(uniforms.anisotropy_rotation, 1.25);
}

/// An isotropic material (anisotropy 0, no lobe flag) keeps the deferred
/// G-buffer route with the anisotropy fields at rest and the lobe-flag word
/// clear, so the deferred output stays byte-compatible and, even were the flag
/// forced on, `pbr_light` keys the anisotropic branch on a non-zero strength.
#[test]
fn anisotropy_zero_material_stays_deferred_byte_compatible() {
    let material = PbrMaterial {
        anisotropy_strength: 0.0,
        anisotropy_rotation: 0.0,
        lobe_flags: 0,
        ..Default::default()
    };
    let info = material.pass_info();
    assert!(info.passes.contains(MaterialPassMask::GBUFFER));
    assert!(!info.passes.contains(MaterialPassMask::FORWARD_PBR));
    let uniforms = material.to_uniforms();
    assert_eq!(uniforms.texture_flags[1], 0);
    assert_eq!(uniforms.anisotropy_strength, 0.0);
    assert_eq!(uniforms.anisotropy_rotation, 0.0);
}

// ---------------------------------------------------------------------------
// 2. Graph ordering (no GPU)
// ---------------------------------------------------------------------------

/// The forward-opaque pass must compile after deferred_lighting: it loads the
/// G-buffer depth (read edge on `depth`) and appends to the `hdr` writer chain
/// that deferred_lighting starts. No explicit ordering hints exist; the order
/// emerges from the declared reads/writes alone.
#[test]
fn forward_opaque_pass_orders_after_deferred_lighting() {
    let world = World::new();
    let mut graph = RenderGraph::new(VIEW, VIEW);
    // Register in plugin order (gbuffer, deferred, forward) and compile.
    GBufferFeature.build(&mut graph, &world);
    DeferredLightingFeature.build(&mut graph, &world);
    ForwardOpaquePbrFeature.build(&mut graph, &world);
    graph.set_output("hdr");

    let compiled = graph.compile().expect("graph should compile");
    let names = compiled_pass_names(&graph, &compiled);
    assert_eq!(
        names,
        vec!["gbuffer", "deferred_lighting", "forward_opaque_pbr"]
    );
}

// ---------------------------------------------------------------------------
// 3. GPU behaviour
// ---------------------------------------------------------------------------
