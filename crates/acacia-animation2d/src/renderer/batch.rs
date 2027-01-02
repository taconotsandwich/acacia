//! CPU slot/attachment batching, two-color tint combination, deformed 2D
//! tangent-frame computation, and [`SkeletonClipper2D`] polygon clipping.

use acacia_core::engine::EntityBits;
use acacia_core::engine::{ToGlam, glam_slice};
use std::sync::Arc;

use acacia_app::{SortLayer, SortOrder};
use acacia_core::{Asset, AssetId, Color, Entity, FilterMode, Rect, Resource, TextureRef};
use acacia_ecs::{Active, RenderLayers, World, WorldTransform2D};
use acacia_gpu::GpuTextureId;
use acacia_loader::{AssetServer, Handle};
use acacia_render::sort_key;
use acacia_render2d::{
    Render2DView, RenderCamera2D, Sprite, SpriteAtlasTextures, SpriteNormalMapBindings, TextureAtlas,
    camera_2d_target_size, render_2d_view, sort_depth, viewport_rect_from_transform,
};
use glam::{Affine2, Vec2};

use crate::renderer::component::SkeletonRenderer;
use crate::renderer::resources::SkeletonTextureCache2D;
use crate::skeletal_animator::Animator2D;
use crate::skeleton::{
    ResolvedAttachment2D, RuntimeSkinData2D, RuntimeSkinTable2D, Skeleton2D, SkeletonClipper2D, SkeletonPose2D, Skin2D,
    SkinEntryKey, SlotBlendMode,
};
use crate::tracks::DeformState2D;

pub(super) const REGION_INDICES: [u16; 6] = [0, 1, 2, 0, 2, 3];
pub(super) const REGION_LOCAL_UVS: [Vec2; 4] = [
    Vec2::new(0.0, 1.0),
    Vec2::new(1.0, 1.0),
    Vec2::new(1.0, 0.0),
    Vec2::new(0.0, 0.0),
];
const TANGENT_DET_EPSILON: f32 = 1e-10;
const TANGENT_LEN_SQ_EPSILON: f32 = 1e-10;

/// Per-vertex GPU record matching `VertexInput` in `src/shaders/skeleton2d.wgsl`
/// (100 bytes, tightly packed).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct SkeletonVertex2D {
    pub world_pos: [f32; 2],
    pub uv: [f32; 2],
    pub region_bounds: [f32; 4],
    pub light_color: [f32; 4],
    pub dark_color: [f32; 4],
    pub fill_color: [f32; 4],
    pub tangent_basis: [f32; 4],
    pub sort_layer: u32,
}

/// Resolved texture binding key for a [`SkeletonDrawCall2D`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkeletonTextureBinding2D {
    Atlas {
        atlas_id: AssetId,
        gpu_texture: Option<GpuTextureId>,
        normal_image_id: Option<AssetId>,
        normal_gpu_texture: Option<GpuTextureId>,
        filter_mode: FilterMode,
    },
    Override {
        texture_ref: TextureRef,
        gpu_texture: Option<GpuTextureId>,
        filter_mode: FilterMode,
    },
}

impl SkeletonTextureBinding2D {
    pub const fn color_gpu_texture(&self) -> Option<GpuTextureId> {
        match self {
            Self::Atlas { gpu_texture, .. } | Self::Override { gpu_texture, .. } => *gpu_texture,
        }
    }

    pub const fn normal_gpu_texture(&self) -> Option<GpuTextureId> {
        match self {
            Self::Atlas { normal_gpu_texture, .. } => *normal_gpu_texture,
            Self::Override { .. } => None,
        }
    }

    pub const fn filter_mode(&self) -> FilterMode {
        match self {
            Self::Atlas { filter_mode, .. } | Self::Override { filter_mode, .. } => *filter_mode,
        }
    }
}

/// One coalesced indexed draw call emitted by [`prepare_skeleton_frame_2d`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkeletonDrawCall2D {
    pub entity: Entity,
    pub sort_key: u128,
    pub blend_mode: SlotBlendMode,
    pub premultiplied_alpha: bool,
    pub texture: SkeletonTextureBinding2D,
    pub index_offset: u32,
    pub index_count: u32,
    pub base_vertex: i32,
}

/// Per-frame CPU-prepared vertex, index, and painter draw stream for all active
/// [`SkeletonRenderer`] entities.
#[derive(Debug, Default, Clone)]
pub struct SkeletonPreparedFrame2D {
    pub vertices: Vec<SkeletonVertex2D>,
    pub indices: Vec<u16>,
    pub draws: Vec<SkeletonDrawCall2D>,
    pub drawn_attachments: usize,
    pub culled_attachments: usize,
}

impl Resource for SkeletonPreparedFrame2D {}

impl SkeletonPreparedFrame2D {
    pub const fn new() -> Self {
        Self {
            vertices: Vec::new(),
            indices: Vec::new(),
            draws: Vec::new(),
            drawn_attachments: 0,
            culled_attachments: 0,
        }
    }

    pub fn clear(&mut self) {
        self.vertices.clear();
        self.indices.clear();
        self.draws.clear();
        self.drawn_attachments = 0;
        self.culled_attachments = 0;
    }
}

/// Retained scratch buffers reused across frames by [`prepare_skeleton_frame_2d`].
#[derive(Debug, Default)]
pub struct SkeletonBatchScratch2D {
    pub clipper: SkeletonClipper2D,
    pub pending_clip_polygon: Vec<Vec2>,
    pub deformed_positions: Vec<Vec2>,
    pub world_positions: Vec<Vec2>,
    pub remapped_uvs: Vec<Vec2>,
    pub clipped_positions: Vec<Vec2>,
    pub clipped_uvs: Vec<Vec2>,
    pub clipped_indices: Vec<u16>,
    pub tangents: Vec<Vec2>,
    pub bitangents: Vec<Vec2>,
}

impl Resource for SkeletonBatchScratch2D {}

pub(crate) fn resolve_asset_arc<T: Asset + 'static>(
    handle: &Handle<T>,
    server: Option<&AssetServer>,
) -> Option<Arc<T>> {
    if let Some(val) = handle.get() {
        return Some(val);
    }
    let srv = server?;
    let id = handle.id();
    if id == AssetId::NIL {
        return None;
    }
    let canonical = srv
        .get_handle::<T>(id)
        .or_else(|| srv.has_catalog_entry(id).then(|| srv.load::<T>(id)))?;
    canonical.get()
}

pub(crate) fn resolve_mesh_deform_offsets<'a>(
    deform_state: &'a DeformState2D,
    slot_index: u16,
    attachment_name: &str,
    parent_mesh: Option<&SkinEntryKey>,
    deform_inherit: bool,
) -> Option<&'a [Vec2]> {
    if let Some(own) = deform_state.offsets(slot_index, attachment_name) {
        return Some(own);
    }
    if deform_inherit && let Some(parent) = parent_mesh {
        return deform_state.offsets(parent.slot, &parent.name);
    }
    None
}

/// Exclusive `Phase::PreRender` entry point preparing skeletal draws for the
/// active 2D render view.
pub fn prepare_skeleton_frame_system(world: &mut World) {
    let active_cam = acacia_render2d::active_render_camera_2d(world);
    prepare_skeleton_frame_2d(world, active_cam.as_ref());
}

/// Prepares [`SkeletonPreparedFrame2D`] for `camera` (or the active `Render2DView`
/// when `camera` is `None`).
pub fn prepare_skeleton_frame_2d(world: &mut World, camera: Option<&RenderCamera2D>) {
    let mut prepared = world.remove_resource::<SkeletonPreparedFrame2D>().unwrap_or_default();
    let mut scratch = world.remove_resource::<SkeletonBatchScratch2D>().unwrap_or_default();
    prepared.clear();

    let resolved_view = camera
        .copied()
        .map(Render2DView::Camera2D)
        .or_else(|| render_2d_view(world));
    let culling_mask = resolved_view.map(|view| match view {
        Render2DView::Camera2D(cam) => cam.camera.culling_mask().value(),
        Render2DView::World3D { culling_mask, .. } => culling_mask,
    });
    if culling_mask == Some(0) {
        world.insert_resource(scratch);
        world.insert_resource(prepared);
        return;
    }
    let viewport = match resolved_view {
        Some(Render2DView::Camera2D(cam)) => {
            let size = camera_2d_target_size(world, &cam.camera);
            if size.width() > 0 && size.height() > 0 {
                let settings = acacia_render2d::Render2DSettings::from_world(world);
                Some(viewport_rect_from_transform(
                    &cam.camera,
                    &cam.transform,
                    &size,
                    &settings,
                ))
            } else {
                None
            }
        }
        Some(Render2DView::World3D { .. }) | None => None,
    };

    let any_previous = acacia_ecs::engine::has_any_previous_pose_2d(world);
    let alpha = if any_previous {
        acacia_ecs::engine::world_interpolation_alpha(world)
    } else {
        1.0
    };

    let server = world.get_resource::<AssetServer>();
    let runtime_skins = world.get_resource::<RuntimeSkinTable2D>();
    let atlas_cache = world.get_resource::<SpriteAtlasTextures>();
    let normal_cache = world.get_resource::<SpriteNormalMapBindings>();
    let override_cache = world.get_resource::<SkeletonTextureCache2D>();

    let mut entities: Vec<(Entity, WorldTransform2D)> = Vec::new();
    world.query_each::<(
        Entity,
        &Animator2D,
        &SkeletonRenderer,
        &WorldTransform2D,
        Option<&RenderLayers>,
    ), Active, ()>(|(entity, _animator, renderer, transform, layers)| {
        if !renderer.is_visible() {
            return;
        }
        if let Some(mask) = culling_mask {
            let entity_layers = layers.copied().unwrap_or_default();
            if !entity_layers.intersects(mask) {
                return;
            }
        }
        let visual = if any_previous {
            acacia_ecs::engine::visual_world_transform_2d(world, entity, transform, alpha)
        } else {
            *transform
        };
        entities.push((entity, visual));
    });
    entities.sort_unstable_by_key(|(e, _)| e.index());

    let ctx = BatchResolveContext {
        server: server.as_deref(),
        runtime_skins: runtime_skins.as_deref(),
        atlas_cache: atlas_cache.as_deref(),
        normal_cache: normal_cache.as_deref(),
        override_cache: override_cache.as_deref(),
    };

    for (entity_rank, (entity, visual_transform)) in entities.into_iter().enumerate() {
        let Some(animator) = world.get_component::<Animator2D>(entity) else {
            continue;
        };
        let Some(renderer) = world.get_component::<SkeletonRenderer>(entity) else {
            continue;
        };
        let Some(skeleton) = resolve_asset_arc(animator.skeleton(), ctx.server) else {
            continue;
        };
        let skin = resolve_asset_arc(animator.skin(), ctx.server);
        let runtime_skin = ctx.runtime_skins.and_then(|table| table.get(animator.runtime_skin()));

        let fallback_pose;
        let pose = if animator.pose().bone_count() == skeleton.bones().len()
            && animator.pose().slot_count() == skeleton.slots().len()
        {
            animator.pose()
        } else {
            let mut setup = SkeletonPose2D::new(&skeleton);
            setup.set_flip(animator.flip_x(), animator.flip_y());
            setup.refresh_skin_activity(&skeleton, skin.as_deref(), runtime_skin.as_deref());
            setup.evaluate_world_transforms(&skeleton);
            fallback_pose = setup;
            &fallback_pose
        };

        let depth = sort_depth(world, entity, visual_transform.position().to_glam());
        batch_single_entity(
            entity,
            entity_rank as u32,
            visual_transform.to_matrix().to_glam(),
            depth,
            viewport,
            &skeleton,
            pose,
            animator.deform_state(),
            skin.as_deref(),
            runtime_skin.as_deref(),
            &renderer,
            acacia_render2d::engine::effective_sort_layer(world, entity, renderer.sort_layer),
            &ctx,
            &mut scratch,
            &mut prepared,
        );
    }

    drop((server, runtime_skins, atlas_cache, normal_cache, override_cache));
    world.insert_resource(scratch);
    world.insert_resource(prepared);
}

struct BatchResolveContext<'a> {
    server: Option<&'a AssetServer>,
    runtime_skins: Option<&'a RuntimeSkinTable2D>,
    atlas_cache: Option<&'a SpriteAtlasTextures>,
    normal_cache: Option<&'a SpriteNormalMapBindings>,
    override_cache: Option<&'a SkeletonTextureCache2D>,
}

fn attachment_intersects_viewport(points: &[Vec2], viewport: Option<Rect>) -> bool {
    let Some(vp) = viewport else {
        return true;
    };
    let mut min = Vec2::splat(f32::INFINITY);
    let mut max = Vec2::splat(f32::NEG_INFINITY);
    for &p in points {
        min = min.min(p);
        max = max.max(p);
    }
    min.x <= max.x && min.y <= max.y && acacia_core::engine::rect_between(min, max).intersects_open(vp)
}

#[derive(Default)]
pub(super) struct DeferredClipState {
    pub(super) has_pending_clip: bool,
    pub(super) pending_end_slot: Option<u16>,
    pub(super) culled_end_slot: Option<u16>,
}

impl DeferredClipState {
    pub(super) fn reset(&mut self, clipper: &mut SkeletonClipper2D) {
        clipper.end_clip();
        self.has_pending_clip = false;
        self.pending_end_slot = None;
        self.culled_end_slot = None;
    }

    pub(super) fn activate_if_pending(&mut self, scratch: &mut SkeletonBatchScratch2D) {
        if self.has_pending_clip {
            let _ = scratch
                .clipper
                .begin_clip(&scratch.pending_clip_polygon, self.pending_end_slot);
            self.has_pending_clip = false;
        }
    }

    pub(super) fn finish_slot(&mut self, slot_idx: u16, clipper: &mut SkeletonClipper2D) {
        clipper.finish_slot(slot_idx);
        if self.has_pending_clip && self.pending_end_slot == Some(slot_idx) {
            self.has_pending_clip = false;
            self.pending_end_slot = None;
        }
        if self.culled_end_slot == Some(slot_idx) {
            self.culled_end_slot = None;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn batch_single_entity(
    entity: Entity,
    entity_rank: u32,
    entity_affine: Affine2,
    depth: f32,
    viewport: Option<Rect>,
    skeleton: &Skeleton2D,
    pose: &SkeletonPose2D,
    deform_state: &DeformState2D,
    skin: Option<&Skin2D>,
    runtime_skin: Option<&RuntimeSkinData2D>,
    renderer: &SkeletonRenderer,
    sort_layer: SortLayer,
    ctx: &BatchResolveContext<'_>,
    scratch: &mut SkeletonBatchScratch2D,
    prepared: &mut SkeletonPreparedFrame2D,
) {
    let mut clip_state = DeferredClipState::default();
    clip_state.reset(&mut scratch.clipper);
    let mut part_index: usize = 0;
    let mut sub_draw_in_part: u16 = 0;
    let mut active_part_draw_index: Option<usize> = None;

    let default_tx = entity_affine.matrix2.x_axis.normalize_or(Vec2::X);
    let default_by = entity_affine.matrix2.y_axis.normalize_or(Vec2::Y);

    for (draw_pos, &slot_idx) in pose.draw_order().iter().enumerate() {
        let slot_usize = usize::from(slot_idx);
        let Some(slot_data) = skeleton.slots().get(slot_usize) else {
            continue;
        };
        if draw_pos > 0 && renderer.separator_slots.binary_search(&slot_idx).is_ok() {
            part_index += 1;
            sub_draw_in_part = 0;
            active_part_draw_index = None;
        }
        if !pose.is_bone_active(slot_data.bone) {
            clip_state.finish_slot(slot_idx, &mut scratch.clipper);
            continue;
        }
        let Some(slot_state) = pose.slot(slot_idx) else {
            clip_state.finish_slot(slot_idx, &mut scratch.clipper);
            continue;
        };
        let Some(attachment_name) = slot_state.attachment.as_deref() else {
            clip_state.finish_slot(slot_idx, &mut scratch.clipper);
            continue;
        };
        let Some(attachment) = pose.resolve_slot_attachment(skeleton, slot_idx, skin, runtime_skin) else {
            clip_state.finish_slot(slot_idx, &mut scratch.clipper);
            continue;
        };

        match attachment {
            ResolvedAttachment2D::Clipping(clip) => {
                clip_state.reset(&mut scratch.clipper);
                let offsets = deform_state.offsets(slot_idx, attachment_name);
                if pose.deform_vertices(slot_data.bone, &clip.vertices, offsets, &mut scratch.deformed_positions)
                    && scratch.deformed_positions.len() >= 3
                {
                    scratch.pending_clip_polygon.clear();
                    scratch.pending_clip_polygon.extend(
                        scratch
                            .deformed_positions
                            .iter()
                            .map(|&p| entity_affine.transform_point2(p)),
                    );
                    if attachment_intersects_viewport(&scratch.pending_clip_polygon, viewport) {
                        clip_state.has_pending_clip = true;
                        clip_state.pending_end_slot = clip.end_slot;
                    } else {
                        clip_state.culled_end_slot = Some(clip.end_slot.unwrap_or(u16::MAX));
                    }
                }
            }
            ResolvedAttachment2D::Region {
                sprite,
                offset,
                rotation,
                scale,
                size,
                color: att_color,
                sequence_frames,
            } => {
                if clip_state.culled_end_slot.is_some() {
                    prepared.culled_attachments += 1;
                } else if let Some(quad) = pose.compute_region_quad(
                    slot_data.bone,
                    offset.to_glam(),
                    *rotation,
                    scale.to_glam(),
                    size.to_glam(),
                ) {
                    scratch.world_positions.clear();
                    scratch
                        .world_positions
                        .extend(quad.into_iter().map(|p| entity_affine.transform_point2(p)));
                    if !attachment_intersects_viewport(&scratch.world_positions, viewport) {
                        prepared.culled_attachments += 1;
                    } else {
                        clip_state.activate_if_pending(scratch);
                        let chosen_sprite = select_sequence_sprite(sprite, sequence_frames, slot_state.sequence_index);
                        if let Some((tex_binding, region_bounds, effective_pma)) =
                            resolve_slot_texture(renderer, chosen_sprite, ctx)
                        {
                            remap_uvs_into(&REGION_LOCAL_UVS, region_bounds, &mut scratch.remapped_uvs);
                            emit_clipped_attachment(
                                entity,
                                entity_rank,
                                depth,
                                part_index,
                                &mut sub_draw_in_part,
                                &mut active_part_draw_index,
                                slot_idx,
                                slot_data.blend_mode,
                                slot_state.color,
                                slot_state.dark_color,
                                *att_color,
                                tex_binding,
                                region_bounds,
                                effective_pma,
                                &REGION_INDICES,
                                default_tx,
                                default_by,
                                renderer,
                                sort_layer,
                                scratch,
                                prepared,
                            );
                            prepared.drawn_attachments += 1;
                        }
                    }
                }
            }
            ResolvedAttachment2D::Mesh {
                sprite,
                uvs,
                vertices,
                indices,
                color: att_color,
                parent_mesh,
                deform_inherit,
                sequence_frames,
                ..
            } => {
                if clip_state.culled_end_slot.is_some() {
                    prepared.culled_attachments += 1;
                } else {
                    let ffd = resolve_mesh_deform_offsets(
                        deform_state,
                        slot_idx,
                        attachment_name,
                        parent_mesh.as_ref(),
                        *deform_inherit,
                    );
                    if pose.deform_vertices(slot_data.bone, vertices, ffd, &mut scratch.deformed_positions) {
                        scratch.world_positions.clear();
                        scratch.world_positions.extend(
                            scratch
                                .deformed_positions
                                .iter()
                                .map(|&p| entity_affine.transform_point2(p)),
                        );
                        if !attachment_intersects_viewport(&scratch.world_positions, viewport) {
                            prepared.culled_attachments += 1;
                        } else {
                            clip_state.activate_if_pending(scratch);
                            let chosen_sprite =
                                select_sequence_sprite(sprite, sequence_frames, slot_state.sequence_index);
                            if let Some((tex_binding, region_bounds, effective_pma)) =
                                resolve_slot_texture(renderer, chosen_sprite, ctx)
                            {
                                remap_uvs_into(glam_slice(uvs), region_bounds, &mut scratch.remapped_uvs);
                                emit_clipped_attachment(
                                    entity,
                                    entity_rank,
                                    depth,
                                    part_index,
                                    &mut sub_draw_in_part,
                                    &mut active_part_draw_index,
                                    slot_idx,
                                    slot_data.blend_mode,
                                    slot_state.color,
                                    slot_state.dark_color,
                                    *att_color,
                                    tex_binding,
                                    region_bounds,
                                    effective_pma,
                                    indices,
                                    default_tx,
                                    default_by,
                                    renderer,
                                    sort_layer,
                                    scratch,
                                    prepared,
                                );
                                prepared.drawn_attachments += 1;
                            }
                        }
                    }
                }
            }
            ResolvedAttachment2D::BoundingBox(_) | ResolvedAttachment2D::Path(_) | ResolvedAttachment2D::Point(_) => {}
        }

        clip_state.finish_slot(slot_idx, &mut scratch.clipper);
    }
    clip_state.reset(&mut scratch.clipper);
}

fn select_sequence_sprite<'a>(
    base: &'a Handle<Sprite>,
    sequence_frames: &'a [Handle<Sprite>],
    sequence_index: Option<u32>,
) -> &'a Handle<Sprite> {
    if let Some(idx) = sequence_index
        && let Some(frame) = sequence_frames.get(idx as usize)
    {
        return frame;
    }
    base
}

fn resolve_slot_texture(
    renderer: &SkeletonRenderer,
    sprite_handle: &Handle<Sprite>,
    ctx: &BatchResolveContext<'_>,
) -> Option<(SkeletonTextureBinding2D, [f32; 4], bool)> {
    let sprite = resolve_asset_arc(sprite_handle, ctx.server);
    let atlas: Option<Arc<TextureAtlas>> = sprite
        .as_deref()
        .and_then(|sp| resolve_asset_arc(acacia_render2d::engine::sprite_atlas_handle(sp), ctx.server));
    let region_bounds = match (sprite.as_deref(), atlas.as_deref()) {
        (Some(sp), Some(atl)) => {
            let atlas_w = (atl.width().max(1)) as f32;
            let atlas_h = (atl.height().max(1)) as f32;
            let rect = sp.rect();
            [
                rect.x() / atlas_w,
                rect.y() / atlas_h,
                (rect.x() + rect.width()) / atlas_w,
                (rect.y() + rect.height()) / atlas_h,
            ]
        }
        _ => [0.0, 0.0, 1.0, 1.0],
    };

    if !renderer.texture_override.is_nil() {
        let gpu_texture = ctx.override_cache.and_then(|c| c.get(renderer.texture_override));
        let filter_mode = atlas
            .as_deref()
            .map(TextureAtlas::filter_mode)
            .or_else(|| sprite.as_deref().map(Sprite::filter))
            .unwrap_or(FilterMode::Linear);
        return Some((
            SkeletonTextureBinding2D::Override {
                texture_ref: renderer.texture_override,
                gpu_texture,
                filter_mode,
            },
            region_bounds,
            renderer.premultiplied_alpha,
        ));
    }

    let sprite = sprite?;
    let atlas = atlas?;
    let atlas_id = sprite.atlas().id();
    let gpu_texture =
        acacia_render2d::engine::atlas_gpu_texture(&atlas).or_else(|| ctx.atlas_cache.and_then(|c| c.get(atlas_id)));

    let (normal_image_id, normal_gpu_texture) = match acacia_render2d::engine::sprite_normal_map(&sprite) {
        Some(norm) if norm.id() != AssetId::NIL => {
            let norm_id = norm.id();
            let norm_gpu = ctx.normal_cache.and_then(|c| c.get(norm_id));
            (Some(norm_id), norm_gpu)
        }
        _ => (None, None),
    };

    Some((
        SkeletonTextureBinding2D::Atlas {
            atlas_id,
            gpu_texture,
            normal_image_id,
            normal_gpu_texture,
            filter_mode: atlas.filter_mode(),
        },
        region_bounds,
        renderer.premultiplied_alpha && sprite.premultiplied(),
    ))
}

fn remap_uvs_into(local_uvs: &[Vec2], region_bounds: [f32; 4], out: &mut Vec<Vec2>) {
    let [u_min, v_min, u_max, v_max] = region_bounds;
    let du = u_max - u_min;
    let dv = v_max - v_min;
    out.clear();
    out.reserve(local_uvs.len());
    for &uv in local_uvs {
        out.push(Vec2::new(u_min + uv.x * du, v_min + uv.y * dv));
    }
}

pub(super) fn compute_effective_tints(
    renderer: &SkeletonRenderer,
    slot_index: u16,
    slot_color: Color,
    slot_dark: Option<Color>,
    att_color: Color,
) -> ([f32; 4], [f32; 4]) {
    let slot_override = renderer.slot_tint_override(slot_index);
    let ov_light = slot_override.map_or(Color::WHITE, |ov| ov.color);
    let light = [
        renderer.color.r() * slot_color.r() * ov_light.r() * att_color.r(),
        renderer.color.g() * slot_color.g() * ov_light.g() * att_color.g(),
        renderer.color.b() * slot_color.b() * ov_light.b() * att_color.b(),
        renderer.color.a() * slot_color.a() * ov_light.a() * att_color.a(),
    ];

    let base_dark = slot_override.and_then(|ov| ov.dark_color).or(slot_dark);
    let combined_dark = match (base_dark, renderer.dark_color) {
        (Some(bdc), Some(rdc)) => Some(acacia_core::engine::color(
            (bdc.r() + rdc.r()).min(1.0),
            (bdc.g() + rdc.g()).min(1.0),
            (bdc.b() + rdc.b()).min(1.0),
            1.0,
        )),
        (Some(bdc), None) => Some(bdc),
        (None, Some(rdc)) => Some(rdc),
        (None, None) => None,
    };
    let dark = match combined_dark {
        Some(dc) => [dc.r(), dc.g(), dc.b(), 1.0],
        None => [0.0, 0.0, 0.0, 0.0],
    };
    (light, dark)
}

#[allow(clippy::too_many_arguments)]
fn emit_clipped_attachment(
    entity: Entity,
    entity_rank: u32,
    depth: f32,
    part_index: usize,
    sub_draw_in_part: &mut u16,
    active_part_draw_index: &mut Option<usize>,
    slot_index: u16,
    blend_mode: SlotBlendMode,
    slot_color: Color,
    slot_dark: Option<Color>,
    att_color: Color,
    texture: SkeletonTextureBinding2D,
    region_bounds: [f32; 4],
    premultiplied_alpha: bool,
    raw_indices: &[u16],
    default_tx: Vec2,
    default_by: Vec2,
    renderer: &SkeletonRenderer,
    sort_layer: SortLayer,
    scratch: &mut SkeletonBatchScratch2D,
    prepared: &mut SkeletonPreparedFrame2D,
) {
    let (light_color, dark_color) = compute_effective_tints(renderer, slot_index, slot_color, slot_dark, att_color);
    if light_color[3] <= 0.0 {
        return;
    }

    scratch.clipper.clip_triangles(
        &scratch.world_positions,
        &scratch.remapped_uvs,
        raw_indices,
        &mut scratch.clipped_positions,
        &mut scratch.clipped_uvs,
        &mut scratch.clipped_indices,
    );
    let vcount = scratch.clipped_positions.len();
    if vcount == 0 || scratch.clipped_indices.is_empty() || vcount > usize::from(u16::MAX) {
        return;
    }

    compute_deformed_tangents(
        &scratch.clipped_positions,
        &scratch.clipped_uvs,
        &scratch.clipped_indices,
        default_tx,
        default_by,
        &mut scratch.tangents,
        &mut scratch.bitangents,
    );

    let fill_color = [
        renderer.fill.r(),
        renderer.fill.g(),
        renderer.fill.b(),
        renderer.fill.a(),
    ];

    let can_coalesce = active_part_draw_index
        .and_then(|idx| prepared.draws.get(idx))
        .is_some_and(|last| {
            last.blend_mode == blend_mode
                && last.premultiplied_alpha == premultiplied_alpha
                && last.texture == texture
                && (prepared.vertices.len() - last.base_vertex as usize) + vcount <= usize::from(u16::MAX)
        });

    let draw_idx = if can_coalesce {
        active_part_draw_index.expect("checked Some")
    } else {
        let part_offset = i16::try_from(part_index.saturating_mul(2)).unwrap_or(i16::MAX);
        let part_order = SortOrder::new(renderer.sort_order.value().saturating_add(part_offset));
        let translucent = renderer.color.a() < 1.0 - f32::EPSILON;
        let key = sort_key::encode(
            renderer.sort_layer,
            translucent,
            part_order,
            depth,
            entity_rank,
            *sub_draw_in_part,
        );
        *sub_draw_in_part = sub_draw_in_part.saturating_add(1);
        let new_idx = prepared.draws.len();
        prepared.draws.push(SkeletonDrawCall2D {
            entity,
            sort_key: key,
            blend_mode,
            premultiplied_alpha,
            texture,
            index_offset: prepared.indices.len() as u32,
            index_count: 0,
            base_vertex: prepared.vertices.len() as i32,
        });
        *active_part_draw_index = Some(new_idx);
        new_idx
    };

    let base_vertex_usize = prepared.draws[draw_idx].base_vertex as usize;
    let local_base = (prepared.vertices.len() - base_vertex_usize) as u16;

    prepared.vertices.reserve(vcount);
    for i in 0..vcount {
        let p = scratch.clipped_positions[i];
        let uv = scratch.clipped_uvs[i];
        let tx = scratch.tangents[i];
        let by = scratch.bitangents[i];
        prepared.vertices.push(SkeletonVertex2D {
            world_pos: [p.x, p.y],
            uv: [uv.x, uv.y],
            region_bounds,
            light_color,
            dark_color,
            fill_color,
            tangent_basis: [tx.x, tx.y, by.x, by.y],
            sort_layer: u32::from(sort_layer.index()),
        });
    }

    prepared.indices.reserve(scratch.clipped_indices.len());
    for &idx in &scratch.clipped_indices {
        prepared.indices.push(local_base + idx);
    }
    prepared.draws[draw_idx].index_count += scratch.clipped_indices.len() as u32;
}

fn compute_deformed_tangents(
    positions: &[Vec2],
    uvs: &[Vec2],
    indices: &[u16],
    fallback_tx: Vec2,
    fallback_by: Vec2,
    out_tangents: &mut Vec<Vec2>,
    out_bitangents: &mut Vec<Vec2>,
) {
    let n = positions.len();
    out_tangents.clear();
    out_tangents.resize(n, Vec2::ZERO);
    out_bitangents.clear();
    out_bitangents.resize(n, Vec2::ZERO);

    for &[i0, i1, i2] in indices.as_chunks::<3>().0 {
        let (a, b, c) = (usize::from(i0), usize::from(i1), usize::from(i2));
        if a >= n || b >= n || c >= n {
            continue;
        }
        let dp1 = positions[b] - positions[a];
        let dp2 = positions[c] - positions[a];
        let du1 = uvs[b].x - uvs[a].x;
        let du2 = uvs[c].x - uvs[a].x;
        // Normal-map +Y points up (-V in top-left atlas coordinates), matching `sprite_lit.wgsl`.
        let dv1 = -(uvs[b].y - uvs[a].y);
        let dv2 = -(uvs[c].y - uvs[a].y);
        let det = du1 * dv2 - du2 * dv1;
        let (tri_t, tri_b) = if det.abs() > TANGENT_DET_EPSILON {
            let inv = det.recip();
            ((dp1 * dv2 - dp2 * dv1) * inv, (dp2 * du1 - dp1 * du2) * inv)
        } else {
            (fallback_tx, fallback_by)
        };
        for idx in [a, b, c] {
            out_tangents[idx] += tri_t;
            out_bitangents[idx] += tri_b;
        }
    }

    for i in 0..n {
        let t = out_tangents[i];
        out_tangents[i] = if t.length_squared() > TANGENT_LEN_SQ_EPSILON {
            t.normalize()
        } else {
            fallback_tx
        };
        let b = out_bitangents[i];
        out_bitangents[i] = if b.length_squared() > TANGENT_LEN_SQ_EPSILON {
            b.normalize()
        } else {
            fallback_by
        };
    }
}
