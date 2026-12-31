use acacia_ecs::world::World;
use acacia_render::RenderPassEvent;
use acacia_render::engine::RhiRenderGraph;
use acacia_render::feature::{AcaciaRenderFeature, PipelineSlot};
use acacia_render::sort_key::MAX_ATLAS_INDEX;
use acacia_render::target_settings::RenderTargetSettings;

use crate::atlas_index::{SpriteAtlasIndex, SpriteNormalIndex};
use crate::camera_jobs::camera2d_clears_color;
use crate::camera_selection::{Render2DView, current_camera2d_job, render_2d_view};
use crate::camera2d::camera2d_clear_color;
use crate::gpu_cull::{NonSpriteDraw, NonSpriteDrawKind, SpriteGpuCullerResource};
use crate::gpu_table::SpriteGpuTable;
use crate::pipeline::{SPRITE_STENCIL_FORMAT, SpriteTargetSpace};
use crate::sprite_mask::has_visible_sprite_mask;

use super::contributor::{RenderDrawRegistry2D, RenderPassTarget2D};
use super::cull_pass::{
    PassOutputSizing, ResolvedPassDraws, add_sprite_cull_pass, ensure_special_instance_buffers,
    has_masked_contributor_draw, resolve_pass_draws, resolve_pass_viewport,
};
use super::sprite_batch::{
    submit_gpu_sprite_slice, submit_mask_op_draw, submit_masked_sprite_draw, submit_material_sprite_draw,
    submit_polygon_sprite_draw, submit_table_fallback,
};
#[cfg(feature = "lighting-2d")]
use super::world_lighting;
use super::{SPRITE_NORMAL_TARGET, motion};

/// Stable id for the pass that draws the 2D scene in sort order.
pub const SPRITES_FEATURE_ID: &str = "acacia::sprites";

/// Stable id for the pass that draws the sprites a 3D camera sees among its
/// meshes.
pub const WORLD_SPRITES_FEATURE_ID: &str = "acacia::world_sprites";

/// Graph sentinel written by the GPU sprite cull compute pass and read by the
/// sprite render and motion passes to enforce ordering without dead-code
/// elimination.
pub(crate) const SPRITE_CULL_READY: &str = "sprite_cull_ready";
pub(crate) const WORLD_SPRITE_CULL_READY: &str = "world_sprite_cull_ready";

/// The views a [`AcaciaSpritesFeature`] draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Render2DLayer {
    /// Every view, in a chain only 2D cameras render through.
    All,
    /// A `Camera2D`'s, over the tone-mapped image of a 3D chain.
    Camera2D,
    /// A 3D camera's, among its meshes.
    World3D,
}

impl Render2DLayer {
    fn draws(self, view: &Render2DView) -> bool {
        match self {
            Self::All => true,
            Self::Camera2D => matches!(view, Render2DView::Camera2D(_)),
            Self::World3D => matches!(view, Render2DView::World3D { .. }),
        }
    }
}

/// The sprites pass: draws the 2D scene in sort order. Sprites are native to
/// this crate; optional packages, such as tilemaps, contribute their draws
/// through [`RenderDrawRegistry2D`], and all of them paint in one pass.
pub struct AcaciaSpritesFeature {
    /// Graph resource the pass writes its color attachment into. Defaults to
    /// the swapchain. Use [`Self::with_target`] for an HDR/LDR intermediate.
    pub target: std::borrow::Cow<'static, str>,
    layer: Render2DLayer,
    upscale_uniform: acacia_render::FilterUniformSlot,
}

impl Default for AcaciaSpritesFeature {
    fn default() -> Self {
        Self::with_target(acacia_render::FRAME_TARGET_GRAPH_OUTPUT)
    }
}

impl AcaciaSpritesFeature {
    pub fn new() -> Self {
        Self::default()
    }

    /// Draws every view into `target`.
    pub fn with_target(target: impl Into<std::borrow::Cow<'static, str>>) -> Self {
        Self {
            target: target.into(),
            layer: Render2DLayer::All,
            upscale_uniform: acacia_render::FilterUniformSlot::new("sprites_virtual_upscale"),
        }
    }

    /// Draws a `Camera2D`'s view into `target`, in a 3D chain where
    /// [`AcaciaWorldSpritesFeature`] draws the 3D cameras' sprites.
    pub fn camera_2d_layer(target: impl Into<std::borrow::Cow<'static, str>>) -> Self {
        Self {
            target: target.into(),
            layer: Render2DLayer::Camera2D,
            upscale_uniform: acacia_render::FilterUniformSlot::new("sprites_virtual_upscale"),
        }
    }

    fn world_sprites_inner() -> Self {
        Self {
            target: "hdr".into(),
            layer: Render2DLayer::World3D,
            upscale_uniform: acacia_render::FilterUniformSlot::new("sprites_virtual_upscale"),
        }
    }
}

/// Draws the sprites a 3D camera sees into `hdr` among its meshes,
/// hidden behind nearer ones, so the post effects and the tone map treat
/// them as they treat the meshes.
#[derive(Default)]
pub struct AcaciaWorldSpritesFeature;

impl AcaciaWorldSpritesFeature {
    pub fn new() -> Self {
        Self
    }
}

impl AcaciaRenderFeature for AcaciaWorldSpritesFeature {
    fn id(&self) -> &'static str {
        WORLD_SPRITES_FEATURE_ID
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::AfterTransparents)
    }

    fn order(&self) -> i32 {
        100
    }

    fn name(&self) -> &str {
        "World Sprites"
    }

    fn description(&self) -> &str {
        "Draws the sprites a 3D camera sees among its meshes"
    }

    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, world| {
            AcaciaSpritesFeature::world_sprites_inner().build_layer(graph, world);
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for AcaciaWorldSpritesFeature {
    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("hdr".into())]
    }

    fn draws_in_output(&self, world: &World) -> bool {
        render_2d_view(world).is_some_and(|view| Render2DLayer::World3D.draws(&view))
    }
}

fn light2d_active(world: &World) -> bool {
    #[cfg(feature = "lighting-2d")]
    {
        world.get_resource::<acacia_light2d::LightActive2D>().is_some()
    }
    #[cfg(not(feature = "lighting-2d"))]
    {
        let _ = world;
        false
    }
}

fn render2d_target_format(
    world: &World,
    graph: &RhiRenderGraph,
    settings: &RenderTargetSettings,
    target: &str,
) -> acacia_rhi::TextureFormat {
    if target == acacia_render::FRAME_TARGET_GRAPH_OUTPUT {
        return acacia_render::graph_output_format(graph, world).unwrap_or(settings.hdr_format);
    }
    if target == "ldr" {
        return settings.ldr_format;
    }
    settings.hdr_format
}

/// The light the 2D layer writes into `target`: display colours into the
/// frame's output and the tone-mapped `ldr`, and linear, scene-referred light
/// into every other target, an `hdr` intermediate a tone map resolves.
fn render2d_target_space(target: &str) -> SpriteTargetSpace {
    if target == acacia_render::FRAME_TARGET_GRAPH_OUTPUT || target == "ldr" {
        SpriteTargetSpace::Display
    } else {
        SpriteTargetSpace::SceneReferred
    }
}

impl AcaciaRenderFeature for AcaciaSpritesFeature {
    fn id(&self) -> &'static str {
        SPRITES_FEATURE_ID
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(self.place().0)
    }

    fn order(&self) -> i32 {
        self.place().1
    }

    fn name(&self) -> &str {
        "Sprites"
    }

    fn description(&self) -> &str {
        "Draws the 2D scene in sort order: sprites and package draws such as tilemaps"
    }

    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, world| {
            self.build_layer(graph, world);
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for AcaciaSpritesFeature {
    fn produces(&self) -> Vec<PipelineSlot> {
        let target = PipelineSlot::Color(self.target.to_string());
        let outputs = vec![target, PipelineSlot::Color(SPRITE_NORMAL_TARGET.to_string())];
        #[cfg(feature = "lighting-2d")]
        let outputs = outputs
            .into_iter()
            .chain([PipelineSlot::Color(acacia_light2d::SHADOW_MAP_2D_NAME.into())])
            .collect();
        outputs
    }

    fn draws_in_output(&self, world: &World) -> bool {
        self.layer == Render2DLayer::All || render_2d_view(world).is_some_and(|view| self.layer.draws(&view))
    }
}

struct LayerTarget {
    pass_target: std::borrow::Cow<'static, str>,
    format: acacia_rhi::TextureFormat,
    space: SpriteTargetSpace,
    lit: bool,
    forward_lit: bool,
    virtual_upscale: bool,
    writes_output: bool,
}

struct LayerClear {
    fill: Option<acacia_rhi::Color>,
    clears_output: bool,
}

impl AcaciaSpritesFeature {
    /// The event and order the layer draws at. Into `hdr` a `Camera2D`'s
    /// layer draws over the post effects, just before the tone map resolves
    /// it, and a 2D-only chain's draws first, among the scene; into any other
    /// target the layer draws over the tone-mapped image.
    fn place(&self) -> (RenderPassEvent, i32) {
        match (self.layer, self.target.as_ref()) {
            (Render2DLayer::Camera2D, "hdr") => (RenderPassEvent::PostProcessing, 400),
            (_, "hdr") => (RenderPassEvent::AfterTransparents, 100),
            _ => (RenderPassEvent::AfterPostProcessing, 0),
        }
    }

    fn resolve_layer_clear(
        &self,
        graph: &mut RhiRenderGraph,
        layer_target: &LayerTarget,
        job: Option<crate::camera_selection::RenderCamera2D>,
        view: Option<Render2DView>,
    ) -> LayerClear {
        let mut fill = None;
        let clears_output = match job {
            Some(job) if camera2d_clears_color(&job.camera) => {
                let background = job.camera.background_color;
                if layer_target.lit {
                    graph.set_clear_color(camera2d_clear_color(
                        background,
                        layer_target.format,
                        SpriteTargetSpace::Linear,
                    ));
                } else if graph.clears_color(&layer_target.pass_target) {
                    graph.set_clear_color(camera2d_clear_color(
                        background,
                        layer_target.format,
                        layer_target.space,
                    ));
                } else {
                    fill = Some(camera2d_clear_color(
                        background,
                        layer_target.format,
                        layer_target.space,
                    ));
                }
                true
            }
            Some(_) => false,
            None => {
                if let Some(Render2DView::Camera2D(camera)) = view {
                    let clears = camera2d_clears_color(&camera.camera);
                    if self.target == acacia_render::FRAME_TARGET_GRAPH_OUTPUT && clears {
                        let background = camera.camera.background_color;
                        graph.set_clear_color(camera2d_clear_color(
                            background,
                            layer_target.format,
                            layer_target.space,
                        ));
                    }
                    clears
                } else {
                    true
                }
            }
        };
        LayerClear { fill, clears_output }
    }

    fn add_virtual_upscale_pass(
        &self,
        graph: &mut RhiRenderGraph,
        format: acacia_rhi::TextureFormat,
        native: (u32, u32, u32, u32),
        clears_output: bool,
    ) {
        let blend = (!clears_output).then_some(acacia_rhi::BlendState::PREMULTIPLIED_ALPHA_BLENDING);
        let filter_target = if graph.has_resource(&self.target) {
            acacia_render::FilterTarget::Existing {
                name: self.target.to_string(),
                format,
            }
        } else {
            acacia_render::FilterTarget::Color {
                name: self.target.to_string(),
                format,
            }
        };
        acacia_render::filters::add_upscale_pass_with_blend(
            graph,
            "sprites_upscale",
            "sprites_virtual",
            filter_target,
            [native.0, native.1, native.2, native.3],
            graph.output_upscale(),
            self.upscale_uniform.clone(),
            blend,
        );
    }

    fn build_layer(&self, graph: &mut RhiRenderGraph, world: &World) {
        let settings = world
            .get_resource::<RenderTargetSettings>()
            .map(|settings| *settings)
            .unwrap_or_default();
        let view = render_2d_view(world).filter(|view| self.layer.draws(view));
        if self.layer != Render2DLayer::All && view.is_none() {
            return;
        }
        let format = render2d_target_format(world, graph, &settings, &self.target);
        let is_world_3d = self.layer == Render2DLayer::World3D || matches!(view, Some(Render2DView::World3D { .. }));
        let lit = !is_world_3d && light2d_active(world);
        let forward_lit = is_world_3d && light2d_active(world);
        #[cfg(feature = "lighting-2d")]
        if lit || forward_lit {
            acacia_render::engine::run_feature_passes(&acacia_light2d::AcaciaShadowRenderFeature2D, graph, world);
        }
        let space = if lit {
            SpriteTargetSpace::Linear
        } else {
            render2d_target_space(&self.target)
        };
        let native = graph.native_output_rect();
        let virtual_upscale = self.target == acacia_render::FRAME_TARGET_GRAPH_OUTPUT
            && !lit
            && matches!(view, Some(Render2DView::Camera2D(_)))
            && ((graph.viewport_width(), graph.viewport_height()) != (native.2, native.3)
                || graph.output_upscale().has_custom_source_uv());
        let pass_target: std::borrow::Cow<'static, str> = if virtual_upscale {
            "sprites_virtual".into()
        } else {
            self.target.clone()
        };
        let writes_output = pass_target == acacia_render::FRAME_TARGET_GRAPH_OUTPUT;
        let layer_target = LayerTarget {
            pass_target,
            format,
            space,
            lit,
            forward_lit,
            virtual_upscale,
            writes_output,
        };
        let job = current_camera2d_job(world);
        if job.is_none()
            && let Some(Render2DView::Camera2D(camera)) = view
        {
            let render2d_settings = crate::camera2d::Render2DSettings::from_world(world);
            let capture = crate::camera2d::pixel_perfect::output_is_capture(world);
            let size = crate::camera2d::camera_2d_target_size(world, &camera.camera);
            let (view_2d, _) =
                crate::view_uniform::sprite_view_data_for_output(&camera, &size, &render2d_settings, None, capture);
            graph.set_layer_2d_view(
                view_2d.unjittered_view_projection,
                camera.camera.viewport(),
                u32::from(camera.camera.culling_mask()),
            );
        }
        let LayerClear { fill, clears_output } = self.resolve_layer_clear(graph, &layer_target, job, view);
        let LayerTarget {
            pass_target,
            format,
            space,
            lit,
            forward_lit,
            virtual_upscale,
            writes_output,
        } = layer_target;
        let depth_format =
            (matches!(view, Some(Render2DView::World3D { .. })) && !writes_output && graph.has_resource("depth"))
                .then_some(settings.depth_format);

        let culling_mask = crate::frame_prep::view_culling_mask(view.as_ref());
        let has_masked_sprites = view.is_some()
            && world
                .get_resource::<SpriteGpuTable>()
                .is_some_and(|table| table.has_masked_sprites_for_mask(culling_mask));
        let use_sprite_stencil = matches!(view, Some(Render2DView::Camera2D(_)))
            && (has_masked_sprites
                || has_visible_sprite_mask(world, culling_mask)
                || has_masked_contributor_draw(world));

        #[cfg(feature = "ui-integration")]
        let world_ui = if matches!(view, Some(Render2DView::Camera2D(_)))
            && !lit
            && settings.sample_count == 1
            && !use_sprite_stencil
        {
            graph.mark_world_ui_interleaved();
            acacia_ui_paint::prepare_world_ui_passes(graph, world, &pass_target, format)
        } else {
            None
        };
        #[cfg(feature = "ui-integration")]
        let world_ui_keys: Vec<u128> = world_ui
            .as_ref()
            .map(|ui| {
                ui.entries
                    .iter()
                    .map(|entry| {
                        acacia_render::sort_key::encode(
                            entry.sort_layer,
                            true,
                            entry.sort_order,
                            0.0,
                            MAX_ATLAS_INDEX,
                            0x7FFF,
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        #[cfg(not(feature = "ui-integration"))]
        let world_ui_keys: Vec<u128> = Vec::new();

        let world_text = if matches!(view, Some(Render2DView::Camera2D(_)))
            && !lit
            && settings.sample_count == 1
            && !use_sprite_stencil
        {
            graph.mark_world_text_interleaved();
            acacia_render::collect_visible_world_text_entries(world)
        } else {
            Vec::new()
        };
        let world_text_keys: Vec<u128> = world_text
            .iter()
            .map(|entry| {
                acacia_render::sort_key::encode(entry.sort_layer, true, entry.sort_order, 0.0, MAX_ATLAS_INDEX, 0x7FFF)
            })
            .collect();

        let has_gpu_sprites = view.is_some()
            && world
                .get_resource::<SpriteGpuTable>()
                .is_some_and(|table| table.gpu_buffer().is_some() && table.quad_live_count_for_mask(culling_mask) > 0);
        let has_polygon_sprites = view.is_some()
            && world
                .get_resource::<SpriteGpuTable>()
                .is_some_and(|table| table.polygon_live_count_for_mask(culling_mask) > 0);
        let has_material_sprites = view.is_some()
            && world
                .get_resource::<SpriteGpuTable>()
                .is_some_and(|table| table.material_live_count_for_mask(culling_mask) > 0);
        let sizing = PassOutputSizing {
            job_native: job.map(|_| native),
            native,
            writes_output,
            output_import: graph.imported_texture(acacia_render::FRAME_TARGET_GRAPH_OUTPUT),
        };
        let (cull_pass_name, cull_ready_name, pass_name) = match self.layer {
            Render2DLayer::World3D => ("sprite_world_cull", WORLD_SPRITE_CULL_READY, "world_sprites"),
            Render2DLayer::All | Render2DLayer::Camera2D => ("sprite_cull", SPRITE_CULL_READY, "sprites"),
        };

        if has_gpu_sprites && let Some(active_view) = view {
            add_sprite_cull_pass(
                graph,
                cull_pass_name,
                cull_ready_name,
                active_view,
                lit || forward_lit,
                use_sprite_stencil,
                (world_ui_keys.clone(), world_text_keys.clone()),
            );
        }

        graph.add_pass(pass_name, move |builder| {
            #[cfg(feature = "ui-integration")]
            let world_ui_handles = world_ui.as_ref().map(|world_ui| world_ui.declare_reads(builder));
            #[cfg(feature = "lighting-2d")]
            let shadow_id = forward_lit.then(|| builder.read(acacia_light2d::SHADOW_MAP_2D_NAME));
            if has_gpu_sprites {
                builder.read_buffer(cull_ready_name);
            }
            let target_id = if lit {
                // The lighting pass lays these over the camera's output, so
                // they stay transparent where nothing draws.
                let clear = acacia_rhi::Color::TRANSPARENT;
                let target_id = builder.write_color_with_clear(&pass_target, format, clear);
                builder.write_color_with_clear(SPRITE_NORMAL_TARGET, crate::pipeline::SPRITE_NORMAL_FORMAT, clear);
                target_id
            } else if virtual_upscale && !clears_output {
                builder.write_color_with_clear(&pass_target, format, acacia_rhi::Color::TRANSPARENT)
            } else {
                builder.write_color(&pass_target, format)
            };
            if depth_format.is_some() {
                builder.read_depth("depth");
            } else if use_sprite_stencil {
                builder.write_depth("sprite_stencil", SPRITE_STENCIL_FORMAT);
                builder.set_stencil(acacia_render::StencilPassConfig {
                    load: acacia_rhi::LoadOp::Clear(0),
                    store: acacia_rhi::StoreOp::Discard,
                });
            }
            builder.set_execute_with_world(move |context, world, resources| {
                use crate::render_resources::SpriteRenderResources;
                use acacia_shader::ShaderVariantCache;

                let Some(view) = view else {
                    return;
                };
                let Some(target_handle) = resources.allocations.attachment_handle(target_id) else {
                    return;
                };
                let Ok(target_texture) = resources.textures.texture(target_handle) else {
                    return;
                };
                let (width, height) = (target_texture.width(), target_texture.height());
                let sample_count = target_texture.sample_count();
                let Some(viewport) = resolve_pass_viewport(view, sizing, (width, height), resources) else {
                    return;
                };

                let shaders = world.get_resource::<ShaderVariantCache>();
                let shaders = shaders.as_deref().map(|cache| &**cache.library());
                let sprites = world.get_resource::<SpriteRenderResources>();
                let stencil_pipelines = if use_sprite_stencil {
                    sprites
                        .as_ref()
                        .and_then(|s| s.stencil_pipelines(resources.gpu, shaders, format, sample_count, space))
                } else {
                    None
                };
                let sprite_pipelines = if use_sprite_stencil {
                    stencil_pipelines.as_ref().map(|sp| sp.unmasked.clone())
                } else {
                    sprites.as_ref().and_then(|sprites| {
                        sprites.pipelines(resources.gpu, shaders, format, sample_count, depth_format, space)
                    })
                };
                let stencil_format = use_sprite_stencil.then_some(SPRITE_STENCIL_FORMAT);
                let registry = world.get_resource::<RenderDrawRegistry2D>();
                let lit_any = lit || forward_lit;

                // Resolve prepared GPU state when sprites are active in this view;
                // otherwise only non-sprite draws (contributors, masked sprites,
                // masks, WorldUI) run.
                let gpu_view = if has_gpu_sprites {
                    world
                        .get_resource::<SpriteGpuCullerResource>()
                        .map(|res| res.lock().prepared_view().clone())
                } else {
                    None
                };
                let draws = resolve_pass_draws(
                    world,
                    view,
                    gpu_view.as_ref(),
                    has_polygon_sprites,
                    has_masked_sprites,
                    has_material_sprites,
                    use_sprite_stencil,
                    &world_ui_keys,
                    &world_text_keys,
                );

                if !has_gpu_sprites && draws.non_sprite_draws.is_empty() && fill.is_none() {
                    return;
                }

                let target_srgb_encode = space == SpriteTargetSpace::Display && !format.is_srgb();
                let special_buffers = ensure_special_instance_buffers(world, resources.gpu, &draws, target_srgb_encode);

                #[cfg(feature = "lighting-2d")]
                let lighting = if let Some(shadow_id) = shadow_id {
                    let Some(sprites) = sprites.as_ref() else {
                        return;
                    };
                    let Some(group) = world_lighting::bind(world, resources, &sprites.lighting_bgl, shadow_id) else {
                        return;
                    };
                    Some(group)
                } else {
                    None
                };

                let gpu_draw_buffers = if let (Some(v), Some(sprite_res)) = (&gpu_view, sprites.as_ref())
                    && v.gpu_indirect_ok
                    && let (Some(culler_res), Some(atlas_idx), Some(normal_idx)) = (
                        world.get_resource::<SpriteGpuCullerResource>(),
                        world.get_resource::<SpriteAtlasIndex>(),
                        world.get_resource::<SpriteNormalIndex>(),
                    ) {
                    culler_res
                        .lock()
                        .draw_buffers(
                            resources.gpu,
                            sprite_res,
                            resources.textures,
                            &atlas_idx,
                            &normal_idx,
                            v.use_bindless,
                            lit_any,
                        )
                        .ok()
                        .flatten()
                } else {
                    None
                };

                let pass = context.pass();
                if use_sprite_stencil {
                    pass.set_stencil_reference(0);
                }
                #[cfg(feature = "lighting-2d")]
                if let Some(group) = &lighting {
                    pass.set_bind_group(3, group, &[]);
                }
                pass.set_viewport(
                    viewport.x as f32,
                    viewport.y as f32,
                    viewport.width as f32,
                    viewport.height as f32,
                    0.0,
                    1.0,
                );
                pass.set_scissor_rect(viewport.x, viewport.y, viewport.width, viewport.height);
                if let (Some(color), Some(pipelines)) = (fill, sprite_pipelines.as_ref()) {
                    pass.set_pipeline(pipelines.fill(lit));
                    pass.set_blend_constant(color);
                    pass.draw(0..3, 0..1);
                }

                let non_sprite_ctx = NonSpriteDispatchContext {
                    world,
                    resources,
                    registry: registry.as_deref(),
                    format,
                    sample_count,
                    space,
                    lit,
                    lit_any,
                    depth_format,
                    stencil_format,
                    viewport,
                    #[cfg(feature = "ui-integration")]
                    world_ui: world_ui.as_ref(),
                    #[cfg(feature = "ui-integration")]
                    world_ui_handles: world_ui_handles.as_ref(),
                    world_text: &world_text,
                    draws: &draws,
                    polygon_instances: special_buffers.polygon.as_ref(),
                    masked_instances: special_buffers.masked.as_ref(),
                    material_instances: special_buffers.material.as_ref(),
                    mask_instances: special_buffers.mask.as_ref(),
                    sprite_pipelines: sprite_pipelines.as_ref(),
                    stencil_pipelines: stencil_pipelines.as_ref(),
                    sprites: sprites.as_deref(),
                    #[cfg(feature = "lighting-2d")]
                    lighting: lighting.as_ref(),
                };
                let submit_non_sprite = |pass: &mut acacia_gpu::api::RenderPass<'_>, draw: NonSpriteDraw| {
                    submit_non_sprite_draw(&non_sprite_ctx, pass, draw);
                };

                if let (Some(v), Some(buffers), Some(pipelines), Some(sprite_res)) = (
                    gpu_view.as_ref(),
                    gpu_draw_buffers.as_ref(),
                    sprite_pipelines.as_ref(),
                    sprites.as_ref(),
                ) {
                    submit_gpu_sprite_slice(
                        world,
                        pass,
                        resources.gpu,
                        resources.textures,
                        sprite_res,
                        pipelines,
                        buffers,
                        v.use_bindless,
                        v.uniform_filter_mode,
                        lit_any,
                        0,
                    );
                    for (b, range) in v.schedule.non_sprite_groups.iter().enumerate() {
                        for &draw in &draws.non_sprite_draws[range.clone()] {
                            submit_non_sprite(pass, draw);
                        }
                        #[cfg(feature = "lighting-2d")]
                        if let Some(group) = &lighting {
                            pass.set_bind_group(3, group, &[]);
                        }
                        submit_gpu_sprite_slice(
                            world,
                            pass,
                            resources.gpu,
                            resources.textures,
                            sprite_res,
                            pipelines,
                            buffers,
                            v.use_bindless,
                            v.uniform_filter_mode,
                            lit_any,
                            b + 1,
                        );
                    }
                } else if let (Some(v), Some(pipelines), Some(sprite_res)) =
                    (gpu_view.as_ref(), sprite_pipelines.as_ref(), sprites.as_ref())
                {
                    // Capability fallback when bindless or INDIRECT_FIRST_INSTANCE
                    // cannot cover this view's atlas/slice count.
                    submit_table_fallback(
                        world,
                        pass,
                        resources.gpu,
                        resources.textures,
                        sprite_res,
                        pipelines,
                        v,
                        &draws.non_sprite_draws,
                        lit_any,
                        submit_non_sprite,
                    );
                } else {
                    for &draw in &draws.non_sprite_draws {
                        submit_non_sprite(pass, draw);
                    }
                }
            });
        });

        if virtual_upscale {
            self.add_virtual_upscale_pass(graph, format, native, clears_output);
        }

        if self.layer == Render2DLayer::World3D {
            motion::build(graph, world, depth_format, has_gpu_sprites);
        }
    }
}

struct NonSpriteDispatchContext<'a> {
    world: &'a World,
    resources: &'a acacia_render::context::RenderResources<'a>,
    registry: Option<&'a RenderDrawRegistry2D>,
    format: acacia_rhi::TextureFormat,
    sample_count: u32,
    space: SpriteTargetSpace,
    lit: bool,
    lit_any: bool,
    depth_format: Option<acacia_rhi::TextureFormat>,
    stencil_format: Option<acacia_rhi::TextureFormat>,
    viewport: acacia_render::CameraViewportPixels,
    #[cfg(feature = "ui-integration")]
    world_ui: Option<&'a acacia_ui_paint::PreparedWorldUI>,
    #[cfg(feature = "ui-integration")]
    world_ui_handles: Option<&'a acacia_ui_paint::UILayerHandles>,
    world_text: &'a [acacia_render::WorldTextDrawEntry],
    draws: &'a ResolvedPassDraws,
    polygon_instances: Option<&'a (acacia_gpu::api::Buffer, u64)>,
    masked_instances: Option<&'a (acacia_gpu::api::Buffer, u64)>,
    material_instances: Option<&'a (acacia_gpu::api::Buffer, u64)>,
    mask_instances: Option<&'a (acacia_gpu::api::Buffer, u64)>,
    sprite_pipelines: Option<&'a crate::render_resources::SpritePipelines>,
    stencil_pipelines: Option<&'a crate::render_resources::SpriteStencilPipelines>,
    sprites: Option<&'a crate::render_resources::SpriteRenderResources>,
    #[cfg(feature = "lighting-2d")]
    lighting: Option<&'a acacia_gpu::api::BindGroup>,
}

fn submit_non_sprite_draw(
    ctx: &NonSpriteDispatchContext<'_>,
    pass: &mut acacia_gpu::api::RenderPass<'_>,
    draw: NonSpriteDraw,
) {
    let vp = ctx.viewport;
    match draw.kind {
        NonSpriteDrawKind::Contributor {
            contributor_index,
            item_index,
            mask_interaction,
        } => {
            if let Some(contributor) = ctx.registry.and_then(|reg| reg.iter().nth(contributor_index)) {
                let target = RenderPassTarget2D {
                    color_format: ctx.format,
                    sample_count: ctx.sample_count,
                    space: ctx.space,
                    lit: ctx.lit,
                    stencil_format: ctx.stencil_format,
                    mask_interaction,
                };
                contributor.submit(
                    ctx.world,
                    pass,
                    ctx.resources.gpu,
                    ctx.resources.textures,
                    item_index,
                    target,
                );
            }
        }
        #[cfg(feature = "ui-integration")]
        NonSpriteDrawKind::WorldUI(ui_index) => {
            if let Some(world_ui) = ctx.world_ui
                && let Some(layer_handles) = ctx.world_ui_handles
                && let Some(entry) = world_ui.entries.get(ui_index)
            {
                acacia_ui_paint::draw_world_ui_entry(
                    pass,
                    ctx.world,
                    ctx.resources,
                    &world_ui.plans,
                    entry,
                    layer_handles,
                    ctx.format,
                    vp,
                    false,
                );
                pass.set_viewport(vp.x as f32, vp.y as f32, vp.width as f32, vp.height as f32, 0.0, 1.0);
                pass.set_scissor_rect(vp.x, vp.y, vp.width, vp.height);
            }
        }
        NonSpriteDrawKind::WorldText(text_index) => {
            if let Some(entry) = ctx.world_text.get(text_index) {
                acacia_render::draw_world_text_entry(pass, ctx.world, entry, ctx.format, vp, false);
                pass.set_viewport(vp.x as f32, vp.y as f32, vp.width as f32, vp.height as f32, 0.0, 1.0);
                pass.set_scissor_rect(vp.x, vp.y, vp.width, vp.height);
            }
        }
        NonSpriteDrawKind::PolygonSprite(poly_index) => {
            if let (Some(draw), Some(poly_buf), Some(pipelines), Some(sprite_res)) = (
                ctx.draws.polygon_draws.get(poly_index),
                ctx.polygon_instances,
                ctx.sprite_pipelines,
                ctx.sprites,
            ) {
                submit_polygon_sprite_draw(
                    ctx.world,
                    pass,
                    ctx.resources.gpu,
                    ctx.resources.textures,
                    sprite_res,
                    pipelines,
                    poly_buf,
                    draw,
                    poly_index,
                    ctx.lit_any,
                    #[cfg(feature = "lighting-2d")]
                    ctx.lighting,
                );
            }
        }
        NonSpriteDrawKind::MaskedSprite(masked_index) => {
            if let (Some(draw), Some(masked_buf), Some(pipelines), Some(sprite_res)) = (
                ctx.draws.masked_draws.get(masked_index),
                ctx.masked_instances,
                ctx.sprite_pipelines,
                ctx.sprites,
            ) {
                submit_masked_sprite_draw(
                    ctx.world,
                    pass,
                    ctx.resources.gpu,
                    ctx.resources.textures,
                    sprite_res,
                    pipelines,
                    ctx.stencil_pipelines,
                    masked_buf,
                    draw,
                    masked_index,
                    ctx.lit_any,
                    #[cfg(feature = "lighting-2d")]
                    ctx.lighting,
                );
            }
        }
        NonSpriteDrawKind::MaterialSprite(mat_index) => {
            if let (Some(draw), Some(mat_buf), Some(sprite_res)) = (
                ctx.draws.material_draws.get(mat_index),
                ctx.material_instances,
                ctx.sprites,
            ) {
                submit_material_sprite_draw(
                    ctx.world,
                    pass,
                    ctx.resources.gpu,
                    ctx.resources.textures,
                    sprite_res,
                    mat_buf,
                    draw,
                    mat_index,
                    ctx.format,
                    ctx.sample_count,
                    ctx.depth_format,
                    ctx.stencil_format,
                    ctx.lit,
                );
            }
        }
        NonSpriteDrawKind::MaskOp { mask_index, op } => {
            if let (Some(draw), Some(mask_buf), Some(sp), Some(sprite_res)) = (
                ctx.draws.mask_draws.get(mask_index),
                ctx.mask_instances,
                ctx.stencil_pipelines,
                ctx.sprites,
            ) {
                submit_mask_op_draw(
                    ctx.world,
                    pass,
                    ctx.resources.gpu,
                    ctx.resources.textures,
                    sprite_res,
                    sp,
                    mask_buf,
                    draw,
                    mask_index,
                    op,
                    ctx.lit_any,
                );
            }
        }
    }
}

#[cfg(test)]
#[path = "../tests/render_feature/feature/render_pass_tests/mod.rs"]
mod render_pass_tests;
