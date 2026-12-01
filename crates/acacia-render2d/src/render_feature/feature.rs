/// Stable id for the pass that draws the 2D scene in sort order.
pub const SPRITES_FEATURE_ID: &str = "acacia::sprites";

/// Stable id for the pass that draws the sprites a 3D camera sees among its
/// meshes.
pub const WORLD_SPRITES_FEATURE_ID: &str = "acacia::world_sprites";

/// The views a [`SpritesFeature`] draws.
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
pub struct SpritesFeature {
    /// Graph resource the pass writes its color attachment into. Defaults to
    /// the swapchain. Use [`Self::with_target`] for an HDR/LDR intermediate.
    pub target: std::borrow::Cow<'static, str>,
    layer: Render2DLayer,
}

impl Default for SpritesFeature {
    fn default() -> Self {
        Self::with_target(acacia_render::FRAME_TARGET_GRAPH_OUTPUT)
    }
}

impl SpritesFeature {
    pub fn new() -> Self {
        Self::default()
    }

    /// Draws every view into `target`.
    pub fn with_target(target: impl Into<std::borrow::Cow<'static, str>>) -> Self {
        Self {
            target: target.into(),
            layer: Render2DLayer::All,
        }
    }

    /// Draws a `Camera2D`'s view into `target`, in a 3D chain where
    /// [`Self::world_sprites`] draws the 3D cameras' sprites.
    pub fn camera2d_layer(target: impl Into<std::borrow::Cow<'static, str>>) -> Self {
        Self {
            target: target.into(),
            layer: Render2DLayer::Camera2D,
        }
    }

    /// Draws the sprites a 3D camera sees into `hdr` among its meshes,
    /// hidden behind nearer ones, so the post effects and the tone map treat
    /// them as they treat the meshes.
    pub fn world_sprites() -> Self {
        Self {
            target: "hdr".into(),
            layer: Render2DLayer::World3D,
        }
    }
}

fn light2d_active(world: &World) -> bool {
    #[cfg(feature = "lighting-2d")]
    {
        world
            .get_resource::<acacia_light2d::LightActive2D>()
            .is_some()
    }
    #[cfg(not(feature = "lighting-2d"))]
    {
        let _ = world;
        false
    }
}

fn sprite_matches_batch(
    sprite: &CollectedSprite,
    atlas_asset: AssetId,
    normal_texture: Option<GpuTextureId>,
    sort_key: u128,
    lit: bool,
) -> bool {
    sprite.sort_key == sort_key
        && sprite.atlas_asset == atlas_asset
        && (!lit || sprite.normal_texture == normal_texture)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct OrderedRenderDraw2D {
    sort_key: u128,
    kind: OrderedRenderDrawKind2D,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OrderedRenderDrawKind2D {
    Contributor {
        contributor_index: usize,
        item_index: usize,
    },
    SpriteBatch {
        start: usize,
        end: usize,
    },
    #[cfg(feature = "ui-integration")]
    WorldUi(usize),
}

fn collect_sprite_batches(
    sprites: &[CollectedSprite],
    lit: bool,
    output: &mut Vec<OrderedRenderDraw2D>,
) {
    let mut batch_start = 0usize;
    while batch_start < sprites.len() {
        let current_atlas = sprites[batch_start].atlas_asset;
        let current_normal = sprites[batch_start].normal_texture;
        let current_sort_key = sprites[batch_start].sort_key;
        let mut batch_end = batch_start + 1;
        while batch_end < sprites.len()
            && sprite_matches_batch(
                &sprites[batch_end],
                current_atlas,
                current_normal,
                current_sort_key,
                lit,
            )
        {
            batch_end += 1;
        }
        output.push(OrderedRenderDraw2D {
            sort_key: current_sort_key,
            kind: OrderedRenderDrawKind2D::SpriteBatch {
                start: batch_start,
                end: batch_end,
            },
        });
        batch_start = batch_end;
    }
}

fn render2d_target_format(
    world: &World,
    graph: &RenderGraph,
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

impl RenderFeature for SpritesFeature {
    fn id(&self) -> &'static str {
        match self.layer {
            Render2DLayer::World3D => WORLD_SPRITES_FEATURE_ID,
            Render2DLayer::All | Render2DLayer::Camera2D => SPRITES_FEATURE_ID,
        }
    }

    fn name(&self) -> &str {
        match self.layer {
            Render2DLayer::World3D => "World Sprites",
            Render2DLayer::All | Render2DLayer::Camera2D => "Sprites",
        }
    }

    fn description(&self) -> &str {
        match self.layer {
            Render2DLayer::World3D => "Draws the sprites a 3D camera sees among its meshes",
            Render2DLayer::All | Render2DLayer::Camera2D => {
                "Draws the 2D scene in sort order: sprites and package draws such as tilemaps"
            }
        }
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        let target = PipelineSlot::Color(self.target.to_string());
        match self.layer {
            Render2DLayer::World3D => vec![target],
            Render2DLayer::All | Render2DLayer::Camera2D => {
                let outputs = vec![
                    target,
                    PipelineSlot::Color(SPRITE_NORMAL_TARGET.to_string()),
                ];
                #[cfg(feature = "lighting-2d")]
                let outputs = outputs
                    .into_iter()
                    .chain([PipelineSlot::Color(
                        acacia_light2d::SHADOW_MAP_2D_NAME.into(),
                    )])
                    .collect();
                outputs
            }
        }
    }

    fn draws_in_output(&self, world: &World) -> bool {
        self.layer == Render2DLayer::All
            || render2d_view(world).is_some_and(|view| self.layer.draws(&view))
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
        let settings = world
            .get_resource::<RenderTargetSettings>()
            .map(|settings| *settings)
            .unwrap_or_default();
        let view = render2d_view(world).filter(|view| self.layer.draws(view));
        if self.layer != Render2DLayer::All && view.is_none() {
            return;
        }
        let format = render2d_target_format(world, graph, &settings, &self.target);
        // Camera2D uses the fullscreen light pass; world sprites evaluate
        // the same lights before their colour enters the scene tone map.
        let lit = self.layer != Render2DLayer::World3D && light2d_active(world);
        let forward_lit = self.layer == Render2DLayer::World3D && light2d_active(world);
        #[cfg(feature = "lighting-2d")]
        if lit || forward_lit {
            acacia_light2d::ShadowRenderFeature2D.build(graph, world);
        }
        // The lighting pass lights the sprites in linear light and stores
        // them in the display image it composites them onto.
        let space = if lit {
            SpriteTargetSpace::Linear
        } else {
            render2d_target_space(&self.target)
        };
        let job = current_camera2d_job(world);

        // A Camera2D job clears every target it draws into. When its viewport
        // leaves part of the target to other cameras the driver keeps the
        // target instead, and the pass fills the viewport with the colour.
        let mut fill = None;
        match job {
            Some(job) if camera2d_clears_color(&job.camera) => {
                let background = job.camera.background_color;
                if lit {
                    // The lighting pass clears its actual output and keeps
                    // the background separate from the lit sprite buffers.
                    graph.set_clear_color(camera2d_clear_color(
                        background,
                        format,
                        SpriteTargetSpace::Linear,
                    ));
                } else if graph.clears_color(&self.target) {
                    graph.set_clear_color(camera2d_clear_color(background, format, space));
                } else {
                    fill = Some(camera2d_clear_color(background, format, space));
                }
            }
            Some(_) => {}
            None => {
                // An output with no camera clears to the background of the
                // `Camera2D` it draws from.
                if let Some(Render2DView::Camera2D(camera)) = view
                    && self.target == acacia_render::FRAME_TARGET_GRAPH_OUTPUT
                {
                    let background = camera.camera.background_color;
                    graph.set_clear_color(camera2d_clear_color(background, format, space));
                }
            }
        }
        let native = graph.native_output_rect();
        let job_native = job.map(|_| native);
        // A 3D camera's sprites are hidden behind what it drew nearer. The
        // output can be larger than its depth, so only an intermediate
        // target reads it, at the depth's sample count.
        let depth_format = (matches!(view, Some(Render2DView::World3D { .. }))
            && self.target != acacia_render::FRAME_TARGET_GRAPH_OUTPUT
            && graph.has_resource("depth"))
        .then_some(settings.depth_format);

        let target: &str = &self.target;
        #[cfg(feature = "ui-integration")]
        let world_ui = if matches!(view, Some(Render2DView::Camera2D(_))) && !lit && settings.sample_count == 1 {
            graph.mark_world_ui_interleaved();
            acacia_ui_paint::prepare_world_ui_passes(graph, world, target, format)
        } else {
            None
        };
        let pass_name = match self.layer {
            Render2DLayer::World3D => "world_sprites",
            Render2DLayer::All | Render2DLayer::Camera2D => "sprites",
        };

        graph.add_pass(pass_name, move |builder| {
            #[cfg(feature = "ui-integration")]
            if let Some(world_ui) = &world_ui {
                for surface in &world_ui.read_surfaces {
                    builder.read(surface);
                }
            }
            #[cfg(feature = "lighting-2d")]
            if forward_lit {
                builder.read(acacia_light2d::SHADOW_MAP_2D_NAME);
            }
            if lit {
                // The lighting pass lays these over the camera's output, so
                // they stay transparent where nothing draws.
                let clear = acacia_rhi::Color::TRANSPARENT;
                builder.write_color_with_clear(target, format, clear);
                builder.write_color_with_clear(
                    SPRITE_NORMAL_TARGET,
                    crate::pipeline::SPRITE_NORMAL_FORMAT,
                    clear,
                );
            } else {
                builder.write_color(target, format);
            }
            if depth_format.is_some() {
                builder.read_depth("depth");
            }
            let target_name = target.to_owned();
            builder.set_execute_with_world(move |context, world, resources| {
                use crate::frame_prep::SpritePreparedFrame;
                use crate::render_resources::SpriteRenderResources;
                use acacia_shader::ShaderVariantCache;

                let Some(view) = view else {
                    return;
                };
                let attachment = |name: &str| {
                    let id = resources.resource_names.get(name)?;
                    let handle = resources.allocations.attachment_handle(*id)?;
                    resources.textures.texture(handle).ok()
                };
                let Some(target_texture) = attachment(&target_name) else {
                    return;
                };
                let (width, height) = (target_texture.width(), target_texture.height());
                // The target is multisampled when a pass that tests the depth
                // writes it too, and the draws must match it.
                let sample_count = target_texture.sample_count();
                let writes_output = target_name == acacia_render::FRAME_TARGET_GRAPH_OUTPUT;
                let viewport = match (view, job_native) {
                    // The driver renders the job into `native`, the part of the
                    // output its viewport selects; an intermediate target
                    // holds just that part.
                    (Render2DView::Camera2D(camera), Some(native)) => {
                        let output = if writes_output {
                            Some((width, height))
                        } else {
                            attachment(acacia_render::FRAME_TARGET_GRAPH_OUTPUT)
                                .map(|output| (output.width(), output.height()))
                        };
                        let Some((output_width, output_height)) = output else {
                            return;
                        };
                        let Some(rect) = camera_pass_rect(
                            camera
                                .camera
                                .viewport()
                                .pixel_rect(output_width, output_height),
                            native,
                            (!writes_output).then_some((width, height)),
                        ) else {
                            return;
                        };
                        rect
                    }
                    (Render2DView::Camera2D(camera), None) => {
                        camera.camera.viewport().pixel_rect(width, height)
                    }
                    (Render2DView::World3D { .. }, _) if writes_output => {
                        let (x, y, width, height) = native;
                        acacia_render::CameraViewportPixels {
                            x,
                            y,
                            width,
                            height,
                        }
                    }
                    (Render2DView::World3D { .. }, _) => acacia_render::CameraViewportPixels {
                        x: 0,
                        y: 0,
                        width,
                        height,
                    },
                };

                let shaders = world.get_resource::<ShaderVariantCache>();
                let shaders = shaders.as_deref().map(|cache| &**cache.library());
                let sprites = world.get_resource::<SpriteRenderResources>();
                let sprite_pipelines = sprites.as_ref().and_then(|sprites| {
                    sprites.pipelines(
                        resources.gpu,
                        shaders,
                        format,
                        sample_count,
                        depth_format,
                        space,
                    )
                });
                let pass_target = RenderPassTarget2D {
                    color_format: format,
                    sample_count,
                    space,
                    lit,
                };
                let registry = world.get_resource::<RenderDrawRegistry2D>();
                let prepared = world.get_resource::<SpritePreparedFrame>();
                let mut ordered = Vec::new();
                let mut contributed = Vec::new();

                // Contributors prepare their draws for a `Camera2D`'s screen.
                let contributes = matches!(view, Render2DView::Camera2D(_));
                if let Some(registry) = registry.as_ref().filter(|_| contributes) {
                    for (contributor_index, contributor) in registry.iter().enumerate() {
                        contributed.clear();
                        contributor.collect(world, &mut contributed);
                        ordered.extend(contributed.iter().map(|draw| OrderedRenderDraw2D {
                            sort_key: draw.sort_key,
                            kind: OrderedRenderDrawKind2D::Contributor {
                                contributor_index,
                                item_index: draw.item_index,
                            },
                        }));
                    }
                }
                if let Some(prepared) = prepared {
                    collect_sprite_batches(&prepared.sprites, lit || forward_lit, &mut ordered);
                }
                #[cfg(feature = "ui-integration")]
                if let Some(world_ui) = &world_ui {
                    for (ui_index, entry) in world_ui.entries.iter().enumerate() {
                        ordered.push(OrderedRenderDraw2D {
                            sort_key: acacia_render::sort_key::encode(
                                entry.sort_layer,
                                true,
                                entry.sort_order,
                                0.0,
                                MAX_ATLAS_INDEX,
                                0x7FFF,
                            ),
                            kind: OrderedRenderDrawKind2D::WorldUi(ui_index),
                        });
                    }
                }
                if ordered.is_empty() && fill.is_none() {
                    return;
                }

                // Stable sorting preserves contributor registration order and
                // puts contributed draws before sprites when sort keys tie,
                // matching the prior unified tilemap/sprite painter contract.
                ordered.sort_by_key(|draw| draw.sort_key);

                #[cfg(feature = "lighting-2d")]
                let lighting = if forward_lit {
                    let Some(sprites) = sprites else {
                        return;
                    };
                    let Some(group) = world_lighting::bind(world, resources, &sprites.lighting_bgl)
                    else {
                        return;
                    };
                    Some(group)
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
                for draw in ordered {
                    match draw.kind {
                        OrderedRenderDrawKind2D::Contributor {
                            contributor_index,
                            item_index,
                        } => {
                            let Some(contributor) = registry
                                .as_ref()
                                .and_then(|registry| registry.iter().nth(contributor_index))
                            else {
                                continue;
                            };
                            contributor.submit(
                                world,
                                pass,
                                resources.gpu,
                                resources.textures,
                                item_index,
                                pass_target,
                            );
                        }
                        OrderedRenderDrawKind2D::SpriteBatch { start, end } => {
                            if let Some(pipelines) = sprite_pipelines.as_ref() {
                                submit_sprite_batch(
                                    world,
                                    pass,
                                    resources.gpu,
                                    resources.textures,
                                    start..end,
                                    SpriteBatchPipeline::Color {
                                        pipelines,
                                        lit: lit || forward_lit,
                                    },
                                );
                            }
                        }
                        #[cfg(feature = "ui-integration")]
                        OrderedRenderDrawKind2D::WorldUi(ui_index) => {
                            if let Some(world_ui) = &world_ui
                                && let Some(entry) = world_ui.entries.get(ui_index)
                            {
                                acacia_ui_paint::draw_world_ui_entry(
                                    pass,
                                    world,
                                    resources,
                                    &world_ui.plans,
                                    entry,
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
                    }
                }
            });
        });
        if self.layer == Render2DLayer::World3D {
            motion::build(graph, world, depth_format);
        }
    }
}

include!("sprite_batch.rs");

#[cfg(test)]
#[path = "../tests/render_feature/feature/render_pass_tests/mod.rs"]
mod render_pass_tests;
