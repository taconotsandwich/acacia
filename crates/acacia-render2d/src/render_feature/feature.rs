/// The render-feature wrapper. Registered with the render graph through
/// `SpriteRenderPlugin`. Reads the `SpritePreparedFrame` +
/// `SpriteInstanceBuffer` resources built each frame by
/// `prepare_sprite_frame_system` (in PreRender) and emits draw calls,
/// batched by atlas, into the `hdr` color attachment.
/// 2D sprite render feature.
///
/// By default writes to the always-imported `"swapchain"` graph resource so a
/// pure-2D project (no 3D material features in the pipeline) renders directly
/// to the window. Set `target` to `"hdr"` to slot the sprite pass into the 3D
/// HDR chain — sprites then composite over whatever earlier features (opaques,
/// skybox, etc.) produced before the tonemap/composite stage runs.
///
/// **Light2D MRT activation.** When [`acacia_light2d::Light2DActive`] is in
/// the world, the sprite pass switches to a multi-render-target pipeline
/// emitting `sprite_color` (the configured `target`) **and** a second
/// `Rgba8Snorm` `sprite_normal` attachment. The `light2d` render feature
/// reads both. This costs the pipeline rebuild + one extra texture per
/// frame; absent `Light2DActive`, the sprite pass is byte-identical to
/// pre-Phase-3 behavior.
pub struct SpriteRenderFeature {
    /// Graph resource the `sprite_forward` pass writes its color attachment
    /// into. Defaults to [`FRAME_TARGET_GRAPH_OUTPUT`](acacia_render::FRAME_TARGET_GRAPH_OUTPUT)
    /// (the swapchain). Use [`Self::with_target`] to override for HDR/offscreen
    /// targets.
    pub target: std::borrow::Cow<'static, str>,
}

impl Default for SpriteRenderFeature {
    fn default() -> Self {
        Self {
            target: acacia_render::FRAME_TARGET_GRAPH_OUTPUT.into(),
        }
    }
}

impl SpriteRenderFeature {
    /// Construct with the default swapchain target.
    pub fn new() -> Self {
        Self::default()
    }

    /// Construct targeting a specific graph resource (e.g. `"hdr"`).
    pub fn with_target(target: impl Into<std::borrow::Cow<'static, str>>) -> Self {
        Self {
            target: target.into(),
        }
    }
}

/// Returns `true` when the sprite pass should run in lit/MRT mode this
/// frame. Equivalent to checking that `Light2DActive` is in the world.
///
/// Centralized so the `build()` path and `produces()` answer agree, and so
/// the test suite has a single function to drive in unit tests without
/// reflecting a `&dyn RenderFeature`.
fn light2d_active(world: &World) -> bool {
    #[cfg(feature = "lighting-2d")]
    {
        world
            .get_resource::<acacia_light2d::Light2DActive>()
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
    normal_texture: Option<TextureHandle>,
    lit: bool,
) -> bool {
    sprite.atlas_asset == atlas_asset && (!lit || sprite.normal_texture == normal_texture)
}

impl RenderFeature for SpriteRenderFeature {
    fn id(&self) -> &'static str {
        "acacia::render2d"
    }

    fn name(&self) -> &str {
        "Sprite Renderer"
    }

    fn description(&self) -> &str {
        "Collects, sorts, and draws 2D sprites referenced by SpriteRenderer2D components"
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        // The sprite feature always claims to produce the configured `target`
        // (color) and `sprite_normal`. Whether the second slot actually gets
        // emitted into the graph at build() time depends on Light2DActive;
        // produces() can't see the world but validation only complains about
        // an unsatisfied `requires`, never an "over-produces". The
        // `sprite_normal` slot is only ever consumed by the light2d render
        // feature, which itself is only registered when Light2DActive is in
        // the world — so the conservative-overclaim never reaches a real
        // graph read without a matching write.
        vec![
            PipelineSlot::Color(self.target.to_string()),
            PipelineSlot::Color(SPRITE_NORMAL_TARGET.to_string()),
        ]
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
        let format = if self.target == acacia_render::FRAME_TARGET_GRAPH_OUTPUT {
            world
                .get_resource::<acacia_render::FrameTarget>()
                .map(|ft| ft.format)
                .unwrap_or_else(|| {
                    world
                        .get_resource::<RenderTargetSettings>()
                        .copied()
                        .unwrap_or_default()
                        .hdr_format
                })
        } else {
            world
                .get_resource::<RenderTargetSettings>()
                .copied()
                .unwrap_or_default()
                .hdr_format
        };

        // 2D-only pipelines (target = swapchain) drive the graph clear color
        // from the active `Camera2D.background_color`. The authored color is
        // sRGB-encoded; convert to linear when the attachment is an sRGB
        // format so the gamma encoding wgpu applies on store reproduces the
        // exact authored values. In 3D-mixed pipelines (`with_target("hdr")`)
        // the 3D camera path owns the clear color, so we leave `color_clear`
        // untouched.
        if self.target == acacia_render::FRAME_TARGET_GRAPH_OUTPUT {
            if format.is_srgb() {
                if let Some(color) = active_camera2d_clear_color(world) {
                    graph.set_clear_color(color);
                }
            } else if let Some(bg) = active_camera2d_background(world) {
                graph.set_clear_color(acacia_gpu::api::Color {
                    r: bg[0] as f64,
                    g: bg[1] as f64,
                    b: bg[2] as f64,
                    a: bg[3] as f64,
                });
            }
        }

        let target: &str = &self.target;
        let lit = light2d_active(world);

        graph.add_pass("sprite_forward", move |b| {
            // Write to the configured target. With LoadOp::Load we composite
            // over whatever earlier features produced; the graph-level clear
            // color (set by `sync_camera2d_clear_color_system` for 2D-only
            // pipelines) drives the first-frame background.
            b.write_color(target, format);
            if lit {
                // Phase 3: light2d-active pipeline emits a second color
                // attachment carrying view-space normals. The light2d
                // render feature reads this and uses it for per-pixel
                // directional/point lighting.
                b.write_color(SPRITE_NORMAL_TARGET, crate::pipeline::SPRITE_NORMAL_FORMAT);
            }
            b.set_execute_with_world(move |ctx, world, res| {
                use crate::frame_prep::{SpriteInstanceBuffer, SpritePreparedFrame};
                use crate::render_resources::SpriteRenderResources;
                use crate::view_uniform::SpriteViewBuffer;

                // Required resources — silently no-op if any are missing
                // (e.g. before lazy init completes or no camera in the world).
                let Some(resources) = world.get_resource::<SpriteRenderResources>() else {
                    return;
                };
                let Some(view) = world.get_resource::<SpriteViewBuffer>() else {
                    return;
                };
                let Some(prepared) = world.get_resource::<SpritePreparedFrame>() else {
                    return;
                };
                let Some(instance_res) = world.get_resource::<SpriteInstanceBuffer>() else {
                    return;
                };
                if prepared.sprites.is_empty() {
                    return;
                }
                let Some(instance_buffer) = instance_res.buffer() else {
                    return;
                };

                let pass = ctx.pass();
                pass.set_vertex_buffer(0, resources.quad_vertex_buffer.slice(..));
                pass.set_vertex_buffer(1, instance_buffer.slice(..));
                pass.set_index_buffer(
                    resources.quad_index_buffer.slice(..),
                    acacia_gpu::api::IndexFormat::Uint16,
                );
                pass.set_bind_group(0, &view.bind_group, &[]);

                // Walk sorted sprites and split into batches whenever the
                // atlas changes. Within a batch all instances share the
                // same atlas + alpha mode + pipeline.
                let sprites = &prepared.sprites;
                let atlases = &prepared.atlases;
                let mut batch_start = 0usize;
                while batch_start < sprites.len() {
                    let current_atlas = sprites[batch_start].atlas_asset;
                    let current_normal = sprites[batch_start].normal_texture;
                    let mut batch_end = batch_start + 1;
                    while batch_end < sprites.len()
                        && sprite_matches_batch(
                            &sprites[batch_end],
                            current_atlas,
                            current_normal,
                            lit,
                        )
                    {
                        batch_end += 1;
                    }
                    // Find the matching prepared atlas by asset_id (the
                    // prepared list is in frame.atlases order; small linear
                    // scan is fine for the v1 atlas counts).
                    let Some(prepared_atlas) = atlases.iter().find(|a| a.asset_id == current_atlas)
                    else {
                        batch_start = batch_end;
                        continue;
                    };
                    let Ok(atlas_view) = res.textures.view(prepared_atlas.texture) else {
                        batch_start = batch_end;
                        continue;
                    };

                    let Ok(atlas_bg) =
                        resources.atlas_bind_group(res.gpu, prepared_atlas.texture, atlas_view)
                    else {
                        batch_start = batch_end;
                        continue;
                    };
                    pass.set_bind_group(1, &atlas_bg, &[]);

                    if lit {
                        let normal_handle =
                            current_normal.unwrap_or(resources.default_normal_texture);
                        let Ok(normal_view) = res.textures.view(normal_handle) else {
                            batch_start = batch_end;
                            continue;
                        };
                        let Ok(normal_bg) =
                            resources.normal_bind_group(res.gpu, normal_handle, normal_view)
                        else {
                            batch_start = batch_end;
                            continue;
                        };
                        pass.set_bind_group(2, &normal_bg, &[]);
                    }

                    pass.set_pipeline(
                        resources.pipeline_for_variant(prepared_atlas.alpha_mode, lit),
                    );
                    pass.draw_indexed(0..6, 0, (batch_start as u32)..(batch_end as u32));

                    batch_start = batch_end;
                }
            });
        });
    }
}
