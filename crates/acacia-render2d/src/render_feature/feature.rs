use acacia_ecs::world::World;
use acacia_render::RenderPassEvent;
use acacia_render::camera_pass_rect;
use acacia_render::engine::RhiRenderGraph;
use acacia_render::feature::{AcaciaRenderFeature, PipelineSlot};
use acacia_render::sort_key::MAX_ATLAS_INDEX;
use acacia_render::target_settings::RenderTargetSettings;
use glam::Vec2;

use crate::atlas_index::{SpriteAtlasIndex, SpriteNormalIndex};
use crate::camera_jobs::camera2d_clears_color;
use crate::camera_selection::{Render2DView, current_camera2d_job, render_2d_view};
use crate::camera2d::pixel_perfect::output_is_capture;
use crate::camera2d::{PixelsPerUnit, camera_2d_target_size, camera2d_clear_color, render_viewport_rect_for_output};
use crate::gpu_cull::{
    NonSpriteDraw, NonSpriteDrawKind, PreparedGpuView, SpriteGpuCullerResource, build_slice_schedule, can_use_bindless,
    can_use_gpu_indirect,
};
use crate::gpu_table::{SpriteCullParams, SpriteGpuTable};
use crate::pipeline::SpriteTargetSpace;
use crate::sort::IsometricProjection;

use super::contributor::{RenderDrawRegistry2D, RenderPassTarget2D};
use super::sprite_batch::{submit_gpu_sprite_slice, submit_table_fallback};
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

pub(crate) fn build_cull_params(
    world: &World,
    view: Render2DView,
    sprite_count: u32,
    supports_first_instance: bool,
) -> SpriteCullParams {
    let ppu = world
        .get_resource::<PixelsPerUnit>()
        .map(|ppu| *ppu)
        .unwrap_or_default();
    let iso_axis = world
        .get_resource::<IsometricProjection>()
        .map(|proj| proj.axis)
        .unwrap_or(Vec2::ONE);
    let (viewport_min, viewport_max, cull_bounds, culling_mask) = match view {
        Render2DView::Camera2D(camera) => {
            let screen = camera_2d_target_size(world, &camera.camera);
            let capture = output_is_capture(world);
            let rect =
                render_viewport_rect_for_output(&camera.camera, camera.transform.position(), &screen, &ppu, capture);
            (rect.min(), rect.max(), 1u32, camera.camera.culling_mask)
        }
        Render2DView::World3D { culling_mask, .. } => (Vec2::ZERO, Vec2::ZERO, 0u32, culling_mask),
    };
    SpriteCullParams {
        viewport_min_x: viewport_min.x,
        viewport_min_y: viewport_min.y,
        viewport_max_x: viewport_max.x,
        viewport_max_y: viewport_max.y,
        iso_axis_x: iso_axis.x,
        iso_axis_y: iso_axis.y,
        cull_bounds,
        culling_mask,
        sprite_count,
        sort_capacity: 0,
        slice_count: 1,
        use_first_instance: u32::from(supports_first_instance),
    }
}

fn collect_non_sprite_draws(
    world: &World,
    contributes: bool,
    world_ui_keys: &[u128],
    world_text_keys: &[u128],
) -> Vec<NonSpriteDraw> {
    let mut ordered = Vec::new();
    let mut contributed = Vec::new();
    if contributes && let Some(registry) = world.get_resource::<RenderDrawRegistry2D>() {
        for (contributor_index, contributor) in registry.iter().enumerate() {
            contributed.clear();
            contributor.collect(world, &mut contributed);
            ordered.extend(contributed.iter().map(|draw| NonSpriteDraw {
                sort_key: draw.sort_key,
                kind: NonSpriteDrawKind::Contributor {
                    contributor_index,
                    item_index: draw.item_index,
                },
            }));
        }
    }
    #[cfg(feature = "ui-integration")]
    for (ui_index, &sort_key) in world_ui_keys.iter().enumerate() {
        ordered.push(NonSpriteDraw {
            sort_key,
            kind: NonSpriteDrawKind::WorldUI(ui_index),
        });
    }
    #[cfg(not(feature = "ui-integration"))]
    let _ = world_ui_keys;
    for (text_index, &sort_key) in world_text_keys.iter().enumerate() {
        ordered.push(NonSpriteDraw {
            sort_key,
            kind: NonSpriteDrawKind::WorldText(text_index),
        });
    }
    // Stable sort preserves contributor registration order.
    ordered.sort_by_key(|draw| draw.sort_key);
    ordered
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

#[derive(Clone, Copy)]
struct PassOutputSizing {
    job_native: Option<(u32, u32, u32, u32)>,
    native: (u32, u32, u32, u32),
    writes_output: bool,
    output_import: Option<acacia_gpu::GpuTextureId>,
}

fn resolve_pass_viewport(
    view: Render2DView,
    sizing: PassOutputSizing,
    target_extent: (u32, u32),
    resources: &acacia_render::context::RenderResources<'_>,
) -> Option<acacia_render::CameraViewportPixels> {
    let (width, height) = target_extent;
    match (view, sizing.job_native) {
        (Render2DView::Camera2D(camera), Some(native)) => {
            let output = if sizing.writes_output {
                Some((width, height))
            } else {
                sizing
                    .output_import
                    .and_then(|handle| resources.textures.texture(handle).ok())
                    .map(|output| (output.width(), output.height()))
            };
            let (output_width, output_height) = output?;
            camera_pass_rect(
                acacia_render::engine::viewport_pixel_rect(camera.camera.viewport(), output_width, output_height),
                native,
                (!sizing.writes_output).then_some((width, height)),
            )
        }
        (Render2DView::Camera2D(camera), None) => Some(acacia_render::engine::viewport_pixel_rect(
            camera.camera.viewport(),
            width,
            height,
        )),
        (Render2DView::World3D { .. }, _) if sizing.writes_output => {
            let (x, y, width, height) = sizing.native;
            Some(acacia_render::CameraViewportPixels { x, y, width, height })
        }
        (Render2DView::World3D { .. }, _) => Some(acacia_render::CameraViewportPixels {
            x: 0,
            y: 0,
            width,
            height,
        }),
    }
}

fn add_sprite_cull_pass(
    graph: &mut RhiRenderGraph,
    cull_pass_name: &'static str,
    cull_ready_name: &'static str,
    active_view: Render2DView,
    lit_any: bool,
    interleaved_keys: (Vec<u128>, Vec<u128>),
) {
    let (ui_keys_for_cull, text_keys_for_cull) = interleaved_keys;
    graph.add_compute_pass(cull_pass_name, move |builder| {
        builder.write_buffer(cull_ready_name, acacia_rhi::BufferUsages::STORAGE, 4);
        builder.set_compute_execute_with_world(move |context, world, resources| {
            use crate::render_resources::SpriteRenderResources;

            let (Some(table), Some(sprite_resources), Some(culler_res)) = (
                world.get_resource::<SpriteGpuTable>(),
                world.get_resource::<SpriteRenderResources>(),
                world.get_resource::<SpriteGpuCullerResource>(),
            ) else {
                return;
            };
            let Some(table_buffer) = table.gpu_buffer() else {
                return;
            };
            let contributes = matches!(active_view, Render2DView::Camera2D(_));
            let non_sprite_draws = collect_non_sprite_draws(world, contributes, &ui_keys_for_cull, &text_keys_for_cull);
            let keys: Vec<u128> = non_sprite_draws.iter().map(|d| d.sort_key).collect();
            let schedule = build_slice_schedule(&keys);

            let atlas_count = world
                .get_resource::<SpriteAtlasIndex>()
                .map_or(0, |idx| idx.entries().len());
            let normal_count = world
                .get_resource::<SpriteNormalIndex>()
                .map_or(1, |idx| idx.textures().len());
            let use_bindless = can_use_bindless(
                atlas_count,
                normal_count,
                lit_any,
                sprite_resources.bindless_atlas_capacity,
                sprite_resources.bindless_normal_capacity,
            );
            let gpu_indirect_ok = can_use_gpu_indirect(
                use_bindless,
                atlas_count,
                normal_count,
                lit_any,
                sprite_resources.supports_first_instance,
                schedule.slice_count(),
            );
            let params = build_cull_params(
                world,
                active_view,
                table.high_water() as u32,
                sprite_resources.supports_first_instance,
            );
            let mut culler = culler_res.lock();
            let encoded_ok = if gpu_indirect_ok {
                match culler.prepare_and_encode(
                    resources.gpu,
                    &sprite_resources,
                    table_buffer,
                    table.gpu_buffer_generation(),
                    context.pass(),
                    params,
                    &schedule.boundary_keys,
                ) {
                    Ok(()) => true,
                    Err(error) => {
                        tracing::warn!(%error, "GPU sprite cull pass failed");
                        false
                    }
                }
            } else {
                false
            };
            culler.set_prepared_view(PreparedGpuView {
                gpu_indirect_ok: encoded_ok,
                use_bindless: encoded_ok && use_bindless,
                params,
                schedule,
                non_sprite_draws,
            });
        });
    });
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
        let lit = self.layer != Render2DLayer::World3D && light2d_active(world);
        let forward_lit = self.layer == Render2DLayer::World3D && light2d_active(world);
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

        #[cfg(feature = "ui-integration")]
        let world_ui = if matches!(view, Some(Render2DView::Camera2D(_))) && !lit && settings.sample_count == 1 {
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

        let world_text = if matches!(view, Some(Render2DView::Camera2D(_))) && !lit && settings.sample_count == 1 {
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

        let culling_mask = crate::frame_prep::view_culling_mask(view.as_ref());
        let has_gpu_sprites = view.is_some()
            && world
                .get_resource::<SpriteGpuTable>()
                .is_some_and(|table| table.gpu_buffer().is_some() && table.live_count_for_mask(culling_mask) > 0);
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
                let sprite_pipelines = sprites.as_ref().and_then(|sprites| {
                    sprites.pipelines(resources.gpu, shaders, format, sample_count, depth_format, space)
                });
                let pass_target = RenderPassTarget2D {
                    color_format: format,
                    sample_count,
                    space,
                    lit,
                };
                let registry = world.get_resource::<RenderDrawRegistry2D>();
                let lit_any = lit || forward_lit;

                // Resolve prepared GPU state when sprites are active in this view;
                // otherwise only non-sprite draws (contributors, WorldUI) run.
                let gpu_view = if has_gpu_sprites {
                    world
                        .get_resource::<SpriteGpuCullerResource>()
                        .map(|res| res.lock().prepared_view().clone())
                } else {
                    None
                };
                let non_sprite_draws = match &gpu_view {
                    Some(v) => v.non_sprite_draws.clone(),
                    None => collect_non_sprite_draws(
                        world,
                        matches!(view, Render2DView::Camera2D(_)),
                        &world_ui_keys,
                        &world_text_keys,
                    ),
                };

                if !has_gpu_sprites && non_sprite_draws.is_empty() && fill.is_none() {
                    return;
                }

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

                let submit_non_sprite = |pass: &mut acacia_gpu::api::RenderPass<'_>, draw: NonSpriteDraw| match draw
                    .kind
                {
                    NonSpriteDrawKind::Contributor {
                        contributor_index,
                        item_index,
                    } => {
                        if let Some(contributor) = registry.as_ref().and_then(|reg| reg.iter().nth(contributor_index)) {
                            contributor.submit(world, pass, resources.gpu, resources.textures, item_index, pass_target);
                        }
                    }
                    #[cfg(feature = "ui-integration")]
                    NonSpriteDrawKind::WorldUI(ui_index) => {
                        if let Some(world_ui) = &world_ui
                            && let Some(layer_handles) = &world_ui_handles
                            && let Some(entry) = world_ui.entries.get(ui_index)
                        {
                            acacia_ui_paint::draw_world_ui_entry(
                                pass,
                                world,
                                resources,
                                &world_ui.plans,
                                entry,
                                layer_handles,
                                format,
                                viewport,
                                false,
                            );
                            pass.set_viewport(
                                viewport.x as f32,
                                viewport.y as f32,
                                viewport.width as f32,
                                viewport.height as f32,
                                0.0,
                                1.0,
                            );
                            pass.set_scissor_rect(viewport.x, viewport.y, viewport.width, viewport.height);
                        }
                    }
                    NonSpriteDrawKind::WorldText(text_index) => {
                        if let Some(entry) = world_text.get(text_index) {
                            acacia_render::draw_world_text_entry(pass, world, entry, format, viewport, false);
                            pass.set_viewport(
                                viewport.x as f32,
                                viewport.y as f32,
                                viewport.width as f32,
                                viewport.height as f32,
                                0.0,
                                1.0,
                            );
                            pass.set_scissor_rect(viewport.x, viewport.y, viewport.width, viewport.height);
                        }
                    }
                };

                if let (Some(v), Some(buffers), Some(pipelines), Some(sprite_res)) = (
                    gpu_view.as_ref(),
                    gpu_draw_buffers.as_ref(),
                    sprite_pipelines.as_ref(),
                    sprites.as_ref(),
                ) {
                    // GPU-driven indirect path: draw slice 0, then interleave
                    // each non-sprite boundary group with the next sprite slice.
                    submit_gpu_sprite_slice(
                        world,
                        pass,
                        resources.gpu,
                        resources.textures,
                        sprite_res,
                        pipelines,
                        buffers,
                        v.use_bindless,
                        lit_any,
                        0,
                    );
                    for (b, range) in v.schedule.non_sprite_groups.iter().enumerate() {
                        for &draw in &non_sprite_draws[range.clone()] {
                            submit_non_sprite(pass, draw);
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
                        &non_sprite_draws,
                        lit_any,
                        submit_non_sprite,
                    );
                } else {
                    for draw in non_sprite_draws {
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

#[cfg(test)]
#[path = "../tests/render_feature/feature/render_pass_tests/mod.rs"]
mod render_pass_tests;
