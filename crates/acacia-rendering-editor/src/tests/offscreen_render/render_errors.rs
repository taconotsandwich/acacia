use acacia_app::App;
use acacia_ecs::World;
use acacia_gpu::TextureStore;
use acacia_render::frame_target::{FrameTarget, FrameTargetDescriptor};

use crate::offscreen_render::{save_frame_target, settle};
use crate::present;

struct FrameOutcomeFeature {
    invalid: bool,
    orphan: bool,
}

impl acacia_render::AcaciaRenderFeature for FrameOutcomeFeature {
    fn id(&self) -> &'static str {
        "fixture::frame_outcome"
    }
    fn name(&self) -> &str {
        "Frame outcome fixture"
    }
    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, _world| {
            graph.add_pass("frame_outcome_fixture", |builder| {
                builder.write_color(
                    acacia_render::FRAME_TARGET_GRAPH_OUTPUT,
                    acacia_rhi::TextureFormat::Rgba8UnormSrgb,
                );
            });
            if self.orphan {
                graph.add_pass("unused_fixture_pass", |builder| {
                    builder.write_color("unused_fixture_output", acacia_rhi::TextureFormat::Rgba8UnormSrgb);
                });
            }
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for FrameOutcomeFeature {
    fn requires(&self) -> Vec<acacia_render::PipelineSlot> {
        if self.invalid {
            vec![acacia_render::PipelineSlot::Color("missing_fixture_input".into())]
        } else {
            Vec::new()
        }
    }
    fn produces(&self) -> Vec<acacia_render::PipelineSlot> {
        vec![acacia_render::PipelineSlot::Color(
            acacia_render::FRAME_TARGET_GRAPH_OUTPUT.into(),
        )]
    }
}

fn frame_outcome_app(gpu: &acacia_gpu::GpuDevice) -> App {
    let mut app = App::new();
    app.add_plugins(acacia_app::MinimalPlugins);
    app.add_plugin(acacia_render::RenderCorePlugin);
    app.add_resource(gpu.clone());
    app.add_resource(TextureStore::new());
    app.add_resource(acacia_gpu::BufferStore::new());
    app.add_resource(acacia_gpu::BufferPool::new());
    app.add_resource(acacia_gpu::TexturePool::new());
    app.add_resource(acacia_render::engine::RhiRenderGraph::new(16, 16));
    let target = FrameTargetDescriptor::game_view(16, 16)
        .with_debug_readback()
        .with_usage(acacia_rhi::TextureUsages::COPY_DST)
        .create(gpu, &mut app.world.resource_mut::<TextureStore>());
    app.add_resource(target);
    app
}

#[test]
fn rendering_errors_fail_the_frame_request_and_a_later_frame_can_recover() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut app = frame_outcome_app(&gpu);
    app.add_exclusive_system(acacia_ecs::Phase::Render, acacia_render::render_pipeline_system);
    for (invalid, orphan) in [
        (true, false),
        (false, true),
        (false, false),
        (true, false),
        (false, false),
    ] {
        let mut pipeline = acacia_render::AcaciaRenderer::new();
        pipeline.add_feature(Box::new(FrameOutcomeFeature { invalid, orphan }));
        app.world.remove_resource::<acacia_render::CameraRenderers>();
        app.add_resource(pipeline);
        acacia_render::config::assemble_renderers(&mut app.world, &acacia_loader::RendererManifest::default()).unwrap();
        let result = settle(&mut app);
        if invalid || orphan {
            let error = result.expect_err("render failure must reach the frame request instead of serving old pixels");
            let expected = if invalid {
                "missing_fixture_input"
            } else {
                "unused_fixture"
            };
            assert!(error.to_string().contains(expected), "{error}");
        } else {
            result.expect("a later successfully rendered frame must recover");
        }
    }
}

#[derive(Clone, Copy)]
struct FrameOutcomeOrder {
    invalid: acacia_core::AssetId,
    first: bool,
    include_invalid: bool,
}
impl acacia_ecs::Resource for FrameOutcomeOrder {}

#[test]
fn a_successful_output_does_not_hide_another_outputs_render_error() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut app = frame_outcome_app(&gpu);
    let invalid = acacia_core::AssetId::new();
    let mut valid = acacia_render::AcaciaRenderer::new();
    valid.add_feature(Box::new(FrameOutcomeFeature {
        invalid: false,
        orphan: false,
    }));
    app.add_resource(valid);
    acacia_render::config::assemble_renderers(&mut app.world, &acacia_loader::RendererManifest::default()).unwrap();
    app.world
        .resource_mut::<acacia_render::CameraRenderers>()
        .insert(invalid, {
            let mut bad = acacia_render::AcaciaRenderer::new();
            bad.add_feature(Box::new(FrameOutcomeFeature {
                invalid: true,
                orphan: false,
            }));
            bad
        });
    app.add_exclusive_system(acacia_ecs::Phase::Render, |world: &mut World| {
        let order = *world.resource::<FrameOutcomeOrder>();
        acacia_render::drive_render_pipeline(
            world,
            |_| Ok(()),
            |world, frame, ()| {
                let bad = acacia_render::RenderOutputDescriptor::default().with_renderer(Some(order.invalid));
                if order.include_invalid && order.first {
                    frame.render_output(world, bad.clone());
                }
                frame.render_output(world, acacia_render::RenderOutputDescriptor::default());
                if order.include_invalid && !order.first {
                    frame.render_output(world, bad);
                }
            },
        );
    });
    for (first, include_invalid) in [(true, true), (false, true), (false, false)] {
        app.add_resource(FrameOutcomeOrder {
            invalid,
            first,
            include_invalid,
        });
        let result = settle(&mut app);
        if include_invalid {
            let error = result.expect_err("a successful output must not hide another output's render error");
            assert!(error.to_string().contains("missing_fixture_input"), "{error}");
        } else {
            result.expect("the next frame without a failing output must recover");
        }
    }
}

#[test]
fn a_failed_frame_is_not_published_or_saved_and_the_next_frame_can_recover() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut app = frame_outcome_app(&gpu);
    app.add_exclusive_system(acacia_ecs::Phase::Render, acacia_render::render_pipeline_system);
    let temp = tempfile::tempdir().unwrap();
    let ring_path = temp.path().join("frame-outcomes.ring");
    let ring = acacia_editor_play::frame_ring::FrameRing::create(
        &ring_path,
        acacia_editor_play::FrameDescriptor::new(1, 16, 16).unwrap(),
        acacia_editor_play::frame_ring::FrameStorage::Memory,
    )
    .unwrap();
    let target = acacia_editor_play::PresentTarget {
        ring_path,
        descriptor: ring.descriptor(),
        scale: 1.0,
    };
    present::open(&mut app.world, &target, &mut None).unwrap();
    for (index, invalid, orphan) in [(0, false, false), (1, true, false), (2, false, true), (3, false, false)] {
        let mut pipeline = acacia_render::AcaciaRenderer::new();
        pipeline.add_feature(Box::new(FrameOutcomeFeature { invalid, orphan }));
        app.world.remove_resource::<acacia_render::CameraRenderers>();
        app.add_resource(pipeline);
        acacia_render::config::assemble_renderers(&mut app.world, &acacia_loader::RendererManifest::default()).unwrap();
        app.update();
        let previous = ring.newest_sequence();
        let result = present::present_frame(&mut app.world);
        present::flush_presented(&app.world);
        let output = temp.path().join(format!("frame-{index}.png"));
        let saved = save_frame_target(&app.world, &output);
        if invalid || orphan {
            result.expect_err("a failed frame must not be published as a new frame");
            saved.expect_err("a failed frame must not be saved as current pixels");
            assert_eq!(ring.newest_sequence(), previous);
            assert!(!output.exists());
        } else {
            result.expect("a later successfully rendered frame must publish");
            saved.expect("a later successfully rendered frame must save");
            assert!(ring.newest_sequence() > previous);
        }
    }
}

#[test]
fn an_empty_pipeline_renders_a_cleared_frame_before_capture() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut app = frame_outcome_app(&gpu);
    app.add_resource(acacia_render::AcaciaRenderer::new());
    acacia_render::config::assemble_renderers(&mut app.world, &acacia_loader::RendererManifest::default()).unwrap();
    app.add_exclusive_system(acacia_ecs::Phase::Render, acacia_render::render_pipeline_system);
    let target = app.world.resource::<FrameTarget>().clone();
    {
        let textures = app.world.resource::<TextureStore>();
        gpu.write_texture(
            acacia_gpu::api::TexelCopyTextureInfo {
                texture: textures.texture(target.texture).unwrap(),
                mip_level: 0,
                origin: acacia_rhi::Origin3d::default(),
                aspect: acacia_rhi::TextureAspect::All,
            },
            &[255, 0, 0, 255].repeat(16 * 16),
            acacia_rhi::BufferDataLayout {
                offset: 0,
                bytes_per_row: Some(16 * 4),
                rows_per_image: Some(16),
            },
            acacia_rhi::Extent3d {
                width: 16,
                height: 16,
                depth_or_array_layers: 1,
            },
        )
        .unwrap();
    }
    settle(&mut app).expect("an empty pipeline must submit the camera clear as a valid frame");
    let textures = app.world.resource::<TextureStore>();
    let pixels = pollster::block_on(acacia_gpu::read_texture_rgba8(
        &gpu,
        textures.texture(target.texture).unwrap(),
        16,
        16,
    ));
    assert!(
        pixels.as_chunks::<4>().0.iter().all(|pixel| *pixel == [0, 0, 0, 255]),
        "an empty output must clear old pixels before capture"
    );
}

#[test]
fn editor_view_runs_custom_render_pipeline_and_falls_back_with_diagnostic_on_failure() {
    struct GreenOverridePipeline;

    impl acacia_render::AcaciaRenderPipeline for GreenOverridePipeline {
        fn render(&mut self, frame: &mut acacia_render::AcaciaRenderPipelineFrame<'_>) {
            frame
                .execute_graph(|graph, _ctx| {
                    let output = graph
                        .frame_output()
                        .ok_or(acacia_render::RenderGraphError::InvalidHandle)?;
                    graph.add_raster_pass("editor_override_green_clear", |pass| {
                        pass.write_color(output)?;
                        pass.clear(acacia_render::ClearDesc::new().with_color(acacia_core::Color::GREEN.to_linear()))?;
                        Ok(())
                    })
                })
                .expect("override clear pass must execute");
        }
    }

    struct PanickingOverridePipeline;

    impl acacia_render::AcaciaRenderPipeline for PanickingOverridePipeline {
        fn render(&mut self, _frame: &mut acacia_render::AcaciaRenderPipelineFrame<'_>) {
            panic!("editor custom render override panic");
        }
    }

    struct AbortingOverrideHost;

    impl acacia_render::RenderPipelineCallback for AbortingOverrideHost {
        fn render_frame(
            &self,
            _frame: &mut acacia_render::AcaciaRenderPipelineFrame<'_>,
        ) -> Result<(), acacia_render::RenderPipelineOverrideError> {
            Err(acacia_render::RenderPipelineOverrideError::ExecutionAborted {
                detail: "managed Render threw".to_owned(),
            })
        }
    }

    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut app = frame_outcome_app(&gpu);
    app.add_resource(acacia_render::AcaciaRenderer::new());
    app.add_resource(acacia_render::RenderPipelineDiagnostics::default());
    acacia_render::config::assemble_renderers(&mut app.world, &acacia_loader::RendererManifest::default()).unwrap();
    app.add_exclusive_system(acacia_ecs::Phase::Render, acacia_render::render_pipeline_system);
    let target = app.world.resource::<FrameTarget>().clone();

    acacia_render::install_render_pipeline(&mut app.world, GreenOverridePipeline);
    settle(&mut app).expect("custom render pipeline override must render in editor view");
    let green_pixels = {
        let textures = app.world.resource::<TextureStore>();
        pollster::block_on(acacia_gpu::read_texture_rgba8(
            &gpu,
            textures.texture(target.texture).unwrap(),
            16,
            16,
        ))
    };
    assert!(
        green_pixels
            .as_chunks::<4>()
            .0
            .iter()
            .all(|pixel| *pixel == [0, 255, 0, 255]),
        "editor view must draw through the installed AcaciaRenderPipeline override"
    );
    assert!(
        app.world
            .resource::<acacia_render::RenderPipelineDiagnostics>()
            .is_empty()
    );

    acacia_render::install_render_pipeline(&mut app.world, PanickingOverridePipeline);
    settle(&mut app).expect("panicking override must fall back to default render_cameras");
    let fallback_pixels = {
        let textures = app.world.resource::<TextureStore>();
        pollster::block_on(acacia_gpu::read_texture_rgba8(
            &gpu,
            textures.texture(target.texture).unwrap(),
            16,
            16,
        ))
    };
    assert!(
        fallback_pixels
            .as_chunks::<4>()
            .0
            .iter()
            .all(|pixel| *pixel == [0, 0, 0, 255]),
        "fallback must render default camera clear instead of freezing green pixels"
    );
    let diagnostics = app
        .world
        .resource_mut::<acacia_render::RenderPipelineDiagnostics>()
        .take();
    assert_eq!(diagnostics.len(), 1);
    assert!(diagnostics[0].fell_back_to_default);
    assert!(matches!(
        diagnostics[0].error,
        acacia_render::RenderPipelineOverrideError::Panicked { ref detail }
            if detail.contains("editor custom render override panic")
    ));

    acacia_render::install_render_pipeline_host(&mut app.world, std::sync::Arc::new(AbortingOverrideHost));
    settle(&mut app).expect("aborting override must fall back to default render_cameras");
    let diagnostics = app
        .world
        .resource_mut::<acacia_render::RenderPipelineDiagnostics>()
        .take();
    assert_eq!(diagnostics.len(), 1);
    assert!(diagnostics[0].fell_back_to_default);
    assert!(matches!(
        diagnostics[0].error,
        acacia_render::RenderPipelineOverrideError::ExecutionAborted { ref detail }
            if detail.contains("managed Render threw")
    ));
}
