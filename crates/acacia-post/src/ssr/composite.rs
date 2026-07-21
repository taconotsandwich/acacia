fn add_ssr_composite_pass(
    graph: &mut RenderGraph,
    resolved_name: &'static str,
    viewport_width: u32,
    viewport_height: u32,
    pipelines: Arc<PostPipelineCell<SsrPipelines>>,
    shaders: Arc<SsrShaderPackages>,
) {
    graph.add_pass("ssr_composite", move |builder| {
        builder.read(resolved_name);
        builder.write_color("hdr", acacia_gpu::TextureFormat::Rgba16Float);
        builder.set_execute(move |context, resources| {
            let Some(&ssr_id) = resources.resource_names.get(resolved_name) else {
                tracing::warn!("ssr_composite: {resolved_name} resource not found");
                return;
            };
            let Some(ssr_handle) = resources.allocations.texture_handle(ssr_id) else {
                tracing::warn!("ssr_composite: {resolved_name} texture handle missing");
                return;
            };
            let Ok(ssr_view) = resources.textures.view(ssr_handle) else {
                tracing::warn!("ssr_composite: {resolved_name} texture view failed");
                return;
            };
            let gpu = resources.gpu;
            let Ok(sampler) = gpu.create_sampler(&SamplerDescriptor {
                label: Some("ssr_composite_sampler"),
                mag_filter: FilterMode::Linear,
                min_filter: FilterMode::Linear,
                ..Default::default()
            }) else {
                return;
            };
            let supports_f16 = gpu.supports_f16();
            let (Some(trace_package), Some(composite_package)) = (
                shaders.trace(supports_f16),
                shaders.composite.as_ref(),
            ) else {
                return;
            };
            let Ok(pipelines) = pipelines.get_or_try_build(
                PostPipelineKey::variant_only(supports_f16),
                || SsrPipelines::build(gpu, trace_package, composite_package),
            ) else {
                return;
            };
            let Ok(bind_group) = gpu.create_bind_group(&BindGroupDescriptor {
                label: Some("ssr_composite_bg"),
                layout: &pipelines.composite_layout,
                entries: &[
                    BindGroupEntry {
                        binding: 0,
                        resource: BindingResource::TextureView(ssr_view),
                    },
                    BindGroupEntry {
                        binding: 1,
                        resource: BindingResource::Sampler(&sampler),
                    },
                ],
            }) else {
                return;
            };
            let pass = context.pass();
            pass.set_pipeline(&pipelines.composite_pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.draw(0..3, 0..1);
            tracing::trace!(
                "ssr_composite: drew fullscreen triangle ({}x{})",
                viewport_width,
                viewport_height,
            );
        });
    });
}
