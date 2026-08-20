use super::*;

#[test]
fn default_lit_material_is_bindless_compatible() {
    assert!(is_bindless_material_compatible(&LitMaterial::default()));
}

#[test]
fn runtime_texture_is_not_bindless_compatible() {
    let material = LitMaterial {
        albedo_runtime_texture: Some(acacia_gpu::Handle::<acacia_gpu::RuntimeTexture>::PLACEHOLDER),
        ..Default::default()
    };

    assert!(!is_bindless_material_compatible(&material));
}

#[test]
fn lit_alpha_modes_opaque_and_cutoff_are_gpu_driven() {
    let opaque = LitMaterial::default();
    assert!(is_gpu_driven_alpha_mode(&opaque));
    let cutoff = LitMaterial {
        alpha_mode: AlphaMode::Cutoff(0.5),
        ..Default::default()
    };
    assert!(is_gpu_driven_alpha_mode(&cutoff));
    let blend = LitMaterial {
        alpha_mode: AlphaMode::Blend,
        ..Default::default()
    };
    assert!(!is_gpu_driven_alpha_mode(&blend));
}

#[test]
fn config_defaults_on() {
    assert!(GpuDrivenLitConfig::default().enabled);
}

#[test]
fn lit_cull_feature_adds_nothing_without_state() {
    let world = World::new();
    let mut graph = RenderGraph::new(64, 64);
    LitGpuCullFeature.build(&mut graph, &world);
    assert_eq!(graph.pass_count(), 0);
}

#[test]
fn forward_plus_active_detects_enabled_feature() {
    use crate::forward_plus::ForwardPlusLightingFeature;

    // No pipeline => not Forward+.
    let mut world = World::new();
    assert!(!forward_plus_active(&world));

    // Pipeline without the Forward+ feature => not Forward+.
    world.insert_resource(RenderPipeline::new());
    assert!(!forward_plus_active(&world));

    // Pipeline WITH the Forward+ feature (enabled) => Forward+.
    let mut pipeline = RenderPipeline::new();
    pipeline.add_feature(Box::new(ForwardPlusLightingFeature::new()));
    world.insert_resource(pipeline);
    assert!(forward_plus_active(&world));
}

/// A dummy `LitGpuDrivenState` for the fallback tests (its fields are never
/// dereferenced on the legacy fallback path).
fn dummy_lit_state() -> LitGpuDrivenState {
    LitGpuDrivenState {
        cull: MultiBatchCull {
            batch_count: 1,
            max_per_batch: 1,
        },
        max_instances: 64,
        representative_material_bg: BindGroupHandle::PLACEHOLDER,
    }
}

#[test]
fn producer_clears_state_when_config_disabled() {
    let mut world = World::new();
    world.insert_resource(GpuDrivenLitConfig { enabled: false });
    // A stale state from a prior frame must be cleared on a disabled frame.
    world.insert_resource(dummy_lit_state());
    world.insert_resource(LitGpuDrivenDraw {
        enabled: true,
        batches: None,
    });

    build_gpu_driven_lit_batches(&mut world);

    assert!(world.get_resource::<LitGpuDrivenState>().is_none());
    assert!(world.get_resource::<LitGpuDrivenDraw>().is_none());
}

#[test]
fn producer_yields_to_unlit_gpu_driven_path() {
    use acacia_render3d::gpu_cull::MultiBatchCull as Cull;

    let mut world = World::new();
    world.insert_resource(GpuDrivenLitConfig { enabled: true });
    // The unlit GPU-driven path claimed the shared cull this frame.
    world.insert_resource(UnlitGpuDrivenState {
        cull: Cull {
            batch_count: 1,
            max_per_batch: 1,
        },
        max_instances: 64,
        representative_material_bg: BindGroupHandle::PLACEHOLDER,
    });
    // Any stale lit state must be cleared (lit yields to unlit this frame).
    world.insert_resource(dummy_lit_state());

    build_gpu_driven_lit_batches(&mut world);

    assert!(
        world.get_resource::<LitGpuDrivenState>().is_none(),
        "lit must yield (clear its state) when the unlit GPU-driven path is active"
    );
}

#[test]
fn producer_clears_state_when_forward_plus_active() {
    use crate::forward_plus::ForwardPlusLightingFeature;

    let mut world = World::new();
    world.insert_resource(GpuDrivenLitConfig { enabled: true });
    let mut pipeline = RenderPipeline::new();
    pipeline.add_feature(Box::new(ForwardPlusLightingFeature::new()));
    world.insert_resource(pipeline);
    world.insert_resource(dummy_lit_state());

    build_gpu_driven_lit_batches(&mut world);

    assert!(
        world.get_resource::<LitGpuDrivenState>().is_none(),
        "lit GPU-driven must fall back to legacy on Forward+ frames"
    );
}
