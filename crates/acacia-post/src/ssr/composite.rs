fn add_ssr_composite_pass(
    graph: &mut RenderGraph,
    resolved_name: &'static str,
    hdr_format: TextureFormat,
    pipeline: Arc<PostPipelineCell<SsrCompositePipeline>>,
    shaders: Arc<SsrShaderPackages>,
) {
    let viewport_width = graph.viewport_width();
    let viewport_height = graph.viewport_height();
    let scene = graph.scene_color().to_owned();
    graph.add_pass("ssr_composite", move |builder| {
        builder.read(resolved_name);
        builder.write_color(&scene, hdr_format);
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
            let Some(package) = shaders.composite.as_ref() else {
                return;
            };
            // "hdr" is multisampled when a pass that tests the depth writes it
            // too, and the composite must draw at its sample count.
            let Some(hdr) = resources
                .resource_names
                .get(scene.as_str())
                .and_then(|id| resources.allocations.attachment_handle(*id))
            else {
                tracing::warn!("ssr_composite: hdr attachment missing");
                return;
            };
            let (Ok(format), Ok(sample_count)) = (
                resources.textures.format(hdr),
                resources.textures.sample_count(hdr),
            ) else {
                return;
            };
            let Ok(pipeline) = pipeline.get_or_try_build(
                PostPipelineKey {
                    supports_f16: gpu.supports_f16(),
                    target_format: format,
                    sample_count,
                },
                || SsrCompositePipeline::build(gpu, package, format, sample_count),
            ) else {
                return;
            };
            let Ok(bind_group) = gpu.create_bind_group(&BindGroupDescriptor {
                label: Some("ssr_composite_bg"),
                layout: &pipeline.layout,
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
            pass.set_pipeline(&pipeline.pipeline);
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
