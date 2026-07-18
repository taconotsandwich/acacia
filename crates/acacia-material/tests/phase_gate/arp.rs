use super::*;

#[test]
fn arp_graph_smoke_common_view_sizes() {
    let sizes = [(320, 180), (1280, 720), (1920, 1080)];

    for (width, height) in sizes {
        let world = World::new();

        let mut forward = RenderGraph::new(width, height);
        OpaqueUnlitFeature.build(&mut forward, &world);
        acacia_material::SkyboxFeature.build(&mut forward, &world);
        TransparentFeature.build(&mut forward, &world);
        TonemapFeature::new().build(&mut forward, &world);
        forward.import_texture("swapchain", acacia_gpu::TextureHandle::PLACEHOLDER);
        CompositeFeature.build(&mut forward, &world);
        forward.set_output("swapchain");
        let compiled = forward.compile().expect("forward ARP graph should compile");
        let names = compiled_pass_names(&forward, &compiled);
        assert_eq!(
            names,
            vec![
                "unlit_forward",
                "skybox",
                "transparent",
                "tonemap",
                "composite",
            ],
            "forward ARP graph changed at {width}x{height}"
        );

        let mut forward_plus = RenderGraph::new(width, height);
        acacia_material::ForwardPlusLightingFeature::new().build(&mut forward_plus, &world);
        OpaqueUnlitFeature.build(&mut forward_plus, &world);
        acacia_material::SkyboxFeature.build(&mut forward_plus, &world);
        TransparentFeature.build(&mut forward_plus, &world);
        TonemapFeature::new().build(&mut forward_plus, &world);
        forward_plus.import_texture("swapchain", acacia_gpu::TextureHandle::PLACEHOLDER);
        CompositeFeature.build(&mut forward_plus, &world);
        forward_plus.set_output("swapchain");
        let compiled = forward_plus
            .compile()
            .expect("Forward Plus ARP graph should compile");
        let names = compiled_pass_names(&forward_plus, &compiled);
        assert_eq!(
            names,
            vec![
                "forward_plus_lighting",
                "unlit_forward",
                "skybox",
                "transparent",
                "tonemap",
                "composite",
            ],
            "Forward Plus ARP graph changed at {width}x{height}"
        );

        let mut deferred = RenderGraph::new(width, height);
        acacia_material::GBufferFeature.build(&mut deferred, &world);
        acacia_post::DepthCopyFeature.build(&mut deferred, &world);
        acacia_material::DecalFeature.build(&mut deferred, &world);
        acacia_post::SsaoFeature::new().build(&mut deferred, &world);
        acacia_material::DeferredLightingFeature.build(&mut deferred, &world);
        OpaqueUnlitFeature.build(&mut deferred, &world);
        acacia_material::SkyboxFeature.build(&mut deferred, &world);
        TransparentFeature.build(&mut deferred, &world);
        acacia_post::BloomFeature::new().build(&mut deferred, &world);
        acacia_post::ColorGradingFeature::new().build(&mut deferred, &world);
        TonemapFeature::new().build(&mut deferred, &world);
        acacia_post::AntiAliasingFeature::new().build(&mut deferred, &world);
        deferred.import_texture("swapchain", acacia_gpu::TextureHandle::PLACEHOLDER);
        CompositeFeature.build(&mut deferred, &world);
        deferred.set_output("swapchain");
        let compiled = deferred
            .compile()
            .expect("deferred ARP graph should compile");
        let names = compiled_pass_names(&deferred, &compiled);
        assert_eq!(
            names,
            vec![
                "gbuffer",
                "depth_copy",
                "decals",
                "ssao",
                "ssao_blur",
                "deferred_lighting",
                "unlit_forward",
                "skybox",
                "transparent",
                "bloom_prefilter",
                "bloom_blur",
                "bloom_combine",
                "color_grading",
                "tonemap",
                "anti_aliasing",
                "composite",
            ],
            "deferred ARP graph changed at {width}x{height}"
        );
    }
}
