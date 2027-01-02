//! Deformed-triangle 2D picking, editor guide geometry extraction, and asset
//! preload collection sharing [`super::batch`]'s exact slot/clipping/sort-key
//! rules.

use acacia_app::SortOrder;
use acacia_core::engine::EntityBits;
use acacia_core::engine::{ToGlam, glam_slice};
use acacia_core::{AssetId, Entity};
use acacia_ecs::{Active, IncludeInactive, World, WorldTransform2D};
use acacia_loader::AssetServer;
use acacia_render::sort_key;
use acacia_render2d::sort_depth;
use glam::{Affine2, Vec2};

use crate::renderer::batch::{
    DeferredClipState, REGION_INDICES, REGION_LOCAL_UVS, SkeletonBatchScratch2D, compute_effective_tints,
    resolve_asset_arc, resolve_mesh_deform_offsets,
};
use crate::renderer::component::SkeletonRenderer;
use crate::skeletal_animator::Animator2D;
use crate::skeleton::{
    ResolvedAttachment2D, RuntimeSkinData2D, RuntimeSkinTable2D, Skeleton2D, SkeletonPose2D, Skin2D, VertexVertices2D,
};
use crate::tracks::DeformState2D;

/// One bone segment in 2D world space for editor viewport guides.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SkeletonBoneGuide2D {
    pub bone_index: u16,
    pub parent_index: Option<u16>,
    pub start: Vec2,
    pub end: Vec2,
    pub length: f32,
}

/// World-space guide geometry for one `(Animator2D, SkeletonRenderer)` entity.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SkeletonGuideGeometry2D {
    pub bones: Vec<SkeletonBoneGuide2D>,
    pub mesh_edges: Vec<[Vec2; 2]>,
    pub ik_targets: Vec<(u16, Vec2)>,
    pub transform_targets: Vec<(u16, Vec2)>,
    pub vertex_weights: Vec<(Vec2, f32)>,
}

/// Asset IDs referenced by all [`Animator2D`] components in `world` (`IncludeInactive`),
/// grouped by `(skeletons, skins, clips_2d, graphs_2d, montages_2d)`.
pub type Animator2DAssetIdBuckets = (Vec<AssetId>, Vec<AssetId>, Vec<AssetId>, Vec<AssetId>, Vec<AssetId>);

/// Collects deduplicated non-nil asset IDs referenced by every [`Animator2D`] in `world`.
pub fn collect_animator_2d_asset_ids(world: &World) -> Animator2DAssetIdBuckets {
    let mut skeletons = Vec::new();
    let mut skins = Vec::new();
    let mut clips = Vec::new();
    let mut graphs = Vec::new();
    let mut montages = Vec::new();

    let push_unique = |vec: &mut Vec<AssetId>, id: AssetId| {
        if id != AssetId::NIL && !vec.contains(&id) {
            vec.push(id);
        }
    };

    world.for_each_instance::<Animator2D>(IncludeInactive, |_, animator| {
        push_unique(&mut skeletons, animator.skeleton().id());
        push_unique(&mut skins, animator.skin().id());
        push_unique(&mut clips, animator.clip().id());
        animator.mixer.for_each_clip_ref(|id| push_unique(&mut clips, id));
        push_unique(&mut graphs, animator.graph_instance.graph_id());
        for inst in animator.montage_instances.values() {
            push_unique(&mut montages, inst.montage_id);
        }
        for outgoing in &animator.outgoing_montages {
            push_unique(&mut montages, outgoing.instance.montage_id);
        }
    });

    (skeletons, skins, clips, graphs, montages)
}

/// Tests `world_point` against all visible, active `(Animator2D, SkeletonRenderer, WorldTransform2D)`
/// entities satisfying `accept_entity`, returning the topmost hit `(painter_sort_key, entity)`
/// across deformed `Region` quads and `Mesh` triangles after `SkeletonClipper2D` polygon clipping.
pub fn pick_skeleton_2d_at(
    world: &World,
    world_point: Vec2,
    accept_entity: impl Fn(Entity) -> bool,
) -> Option<(u128, Entity)> {
    let server = world.get_resource::<AssetServer>();
    let runtime_skins = world.get_resource::<RuntimeSkinTable2D>();

    let mut entities: Vec<(Entity, WorldTransform2D)> = Vec::new();
    world.query_each::<(Entity, &Animator2D, &SkeletonRenderer, &WorldTransform2D), Active, ()>(
        |(entity, _animator, renderer, transform)| {
            if renderer.is_visible() && accept_entity(entity) {
                entities.push((entity, *transform));
            }
        },
    );
    if entities.is_empty() {
        return None;
    }
    entities.sort_unstable_by_key(|(e, _)| e.index());

    let mut scratch = SkeletonBatchScratch2D::default();
    let mut best: Option<(u128, Entity)> = None;

    for (entity_rank, (entity, transform)) in entities.into_iter().enumerate() {
        let Some(animator) = world.get_component::<Animator2D>(entity) else {
            continue;
        };
        let Some(renderer) = world.get_component::<SkeletonRenderer>(entity) else {
            continue;
        };
        let Some(skeleton) = resolve_asset_arc(animator.skeleton(), server.as_deref()) else {
            continue;
        };
        let skin = resolve_asset_arc(animator.skin(), server.as_deref());
        let runtime_skin = runtime_skins
            .as_deref()
            .and_then(|table| table.get(animator.runtime_skin()));

        let mut fallback_pose = None;
        let pose = effective_pose(
            &animator,
            &skeleton,
            skin.as_deref(),
            runtime_skin.as_deref(),
            &mut fallback_pose,
        );
        let depth = sort_depth(world, entity, transform.position().to_glam());

        if let Some(hit_key) = pick_single_entity(
            entity_rank as u32,
            transform.to_matrix().to_glam(),
            depth,
            world_point,
            &skeleton,
            pose,
            animator.deform_state(),
            skin.as_deref(),
            runtime_skin.as_deref(),
            &renderer,
            &mut scratch,
        ) {
            let key = acacia_render2d::engine::contributed_sort_key(world, entity, hit_key);
            if best.is_none_or(|(prev_key, _)| key >= prev_key) {
                best = Some((key, entity));
            }
        }
    }

    best
}

fn effective_pose<'a>(
    animator: &'a Animator2D,
    skeleton: &Skeleton2D,
    skin: Option<&Skin2D>,
    runtime_skin: Option<&RuntimeSkinData2D>,
    fallback_slot: &'a mut Option<SkeletonPose2D>,
) -> &'a SkeletonPose2D {
    *fallback_slot = None;
    if animator.pose().bone_count() == skeleton.bones().len() && animator.pose().slot_count() == skeleton.slots().len()
    {
        animator.pose()
    } else {
        let mut setup = SkeletonPose2D::new(skeleton);
        setup.set_flip(animator.flip_x(), animator.flip_y());
        setup.refresh_skin_activity(skeleton, skin, runtime_skin);
        setup.evaluate_world_transforms(skeleton);
        *fallback_slot = Some(setup);
        fallback_slot.as_ref().expect("populated fallback pose")
    }
}

#[allow(clippy::too_many_arguments)]
fn pick_single_entity(
    entity_rank: u32,
    entity_affine: Affine2,
    depth: f32,
    world_point: Vec2,
    skeleton: &Skeleton2D,
    pose: &SkeletonPose2D,
    deform_state: &DeformState2D,
    skin: Option<&Skin2D>,
    runtime_skin: Option<&RuntimeSkinData2D>,
    renderer: &SkeletonRenderer,
    scratch: &mut SkeletonBatchScratch2D,
) -> Option<u128> {
    let mut clip_state = DeferredClipState::default();
    clip_state.reset(&mut scratch.clipper);
    let mut part_index: usize = 0;
    let mut sub_draw_in_part: u16 = 0;
    let mut best_key: Option<u128> = None;

    for (draw_pos, &slot_idx) in pose.draw_order().iter().enumerate() {
        let Some(slot_data) = skeleton.slots().get(usize::from(slot_idx)) else {
            continue;
        };
        if draw_pos > 0 && renderer.separator_slots.binary_search(&slot_idx).is_ok() {
            part_index += 1;
            sub_draw_in_part = 0;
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
                    clip_state.has_pending_clip = true;
                    clip_state.pending_end_slot = clip.end_slot;
                }
            }
            ResolvedAttachment2D::Region {
                offset,
                rotation,
                scale,
                size,
                color: att_color,
                ..
            } => {
                let (light, _) =
                    compute_effective_tints(renderer, slot_idx, slot_state.color, slot_state.dark_color, *att_color);
                if light[3] > 0.0
                    && let Some(quad) = pose.compute_region_quad(
                        slot_data.bone,
                        offset.to_glam(),
                        *rotation,
                        scale.to_glam(),
                        size.to_glam(),
                    )
                {
                    scratch.world_positions.clear();
                    scratch
                        .world_positions
                        .extend(quad.into_iter().map(|p| entity_affine.transform_point2(p)));
                    clip_state.activate_if_pending(scratch);
                    if test_clipped_triangles(world_point, &REGION_LOCAL_UVS, &REGION_INDICES, scratch) {
                        let key = compute_part_sort_key(renderer, part_index, depth, entity_rank, sub_draw_in_part);
                        best_key = Some(best_key.map_or(key, |prev| prev.max(key)));
                    }
                    sub_draw_in_part = sub_draw_in_part.saturating_add(1);
                }
            }
            ResolvedAttachment2D::Mesh {
                uvs,
                vertices,
                indices,
                color: att_color,
                parent_mesh,
                deform_inherit,
                ..
            } => {
                let (light, _) =
                    compute_effective_tints(renderer, slot_idx, slot_state.color, slot_state.dark_color, *att_color);
                if light[3] > 0.0 {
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
                        clip_state.activate_if_pending(scratch);
                        if test_clipped_triangles(world_point, glam_slice(uvs), indices, scratch) {
                            let key = compute_part_sort_key(renderer, part_index, depth, entity_rank, sub_draw_in_part);
                            best_key = Some(best_key.map_or(key, |prev| prev.max(key)));
                        }
                        sub_draw_in_part = sub_draw_in_part.saturating_add(1);
                    }
                }
            }
            ResolvedAttachment2D::BoundingBox(_) | ResolvedAttachment2D::Path(_) | ResolvedAttachment2D::Point(_) => {}
        }

        clip_state.finish_slot(slot_idx, &mut scratch.clipper);
    }
    clip_state.reset(&mut scratch.clipper);
    best_key
}

fn compute_part_sort_key(
    renderer: &SkeletonRenderer,
    part_index: usize,
    depth: f32,
    entity_rank: u32,
    sub_draw_in_part: u16,
) -> u128 {
    let part_offset = i16::try_from(part_index.saturating_mul(2)).unwrap_or(i16::MAX);
    let part_order = SortOrder::new(renderer.sort_order.value().saturating_add(part_offset));
    let translucent = renderer.color.a() < 1.0 - f32::EPSILON;
    sort_key::encode(
        renderer.sort_layer,
        translucent,
        part_order,
        depth,
        entity_rank,
        sub_draw_in_part,
    )
}

fn test_clipped_triangles(
    world_point: Vec2,
    uvs: &[Vec2],
    raw_indices: &[u16],
    scratch: &mut SkeletonBatchScratch2D,
) -> bool {
    scratch.clipper.clip_triangles(
        &scratch.world_positions,
        uvs,
        raw_indices,
        &mut scratch.clipped_positions,
        &mut scratch.clipped_uvs,
        &mut scratch.clipped_indices,
    );
    let pts = &scratch.clipped_positions;
    for &[i0, i1, i2] in scratch.clipped_indices.as_chunks::<3>().0 {
        let (Some(&a), Some(&b), Some(&c)) = (
            pts.get(usize::from(i0)),
            pts.get(usize::from(i1)),
            pts.get(usize::from(i2)),
        ) else {
            continue;
        };
        if point_in_triangle_2d(world_point, a, b, c) {
            return true;
        }
    }
    false
}

fn point_in_triangle_2d(p: Vec2, a: Vec2, b: Vec2, c: Vec2) -> bool {
    let d1 = (b - a).perp_dot(p - a);
    let d2 = (c - b).perp_dot(p - b);
    let d3 = (a - c).perp_dot(p - c);
    let has_neg = d1 < -1e-6 || d2 < -1e-6 || d3 < -1e-6;
    let has_pos = d1 > 1e-6 || d2 > 1e-6 || d3 > 1e-6;
    !(has_neg && has_pos)
}

/// Extracts world-space bone hierarchy lines, active deformed mesh wireframe
/// edges, IK/transform target markers, and optional per-vertex bone weight
/// heatmap values for `entity`.
pub fn collect_skeleton_2d_guides(
    world: &World,
    entity: Entity,
    selected_bone: Option<u16>,
) -> Option<SkeletonGuideGeometry2D> {
    let animator = world.get_component::<Animator2D>(entity)?;
    let transform = world.get_component::<WorldTransform2D>(entity)?;
    let server = world.get_resource::<AssetServer>();
    let runtime_skins = world.get_resource::<RuntimeSkinTable2D>();
    let skeleton = resolve_asset_arc(animator.skeleton(), server.as_deref())?;
    let skin = resolve_asset_arc(animator.skin(), server.as_deref());
    let runtime_skin = runtime_skins
        .as_deref()
        .and_then(|table| table.get(animator.runtime_skin()));

    let mut fallback = None;
    let pose = effective_pose(
        &animator,
        &skeleton,
        skin.as_deref(),
        runtime_skin.as_deref(),
        &mut fallback,
    );
    let entity_affine = transform.to_matrix().to_glam();

    let mut guides = SkeletonGuideGeometry2D::default();
    for (idx, bone) in skeleton.bones().iter().enumerate() {
        let b_idx = idx as u16;
        if !pose.is_bone_active(b_idx) {
            continue;
        }
        let Some(bone_affine) = pose.bone_world_affine(b_idx) else {
            continue;
        };
        let world_aff = entity_affine * bone_affine;
        let start = world_aff.translation;
        let tip_local = Vec2::new(bone.length.max(0.0), 0.0);
        let end = world_aff.transform_point2(tip_local);
        guides.bones.push(SkeletonBoneGuide2D {
            bone_index: b_idx,
            parent_index: bone.parent,
            start,
            end,
            length: bone.length,
        });
    }

    for (idx, ik) in skeleton.ik_constraints().iter().enumerate() {
        if pose.is_ik_active(idx as u16)
            && let Some(target_aff) = pose.bone_world_affine(ik.target)
        {
            guides
                .ik_targets
                .push((idx as u16, (entity_affine * target_aff).translation));
        }
    }

    for (idx, tc) in skeleton.transform_constraints().iter().enumerate() {
        if pose.is_transform_active(idx as u16)
            && let Some(target_aff) = pose.bone_world_affine(tc.target)
        {
            guides
                .transform_targets
                .push((idx as u16, (entity_affine * target_aff).translation));
        }
    }

    let mut deformed = Vec::new();
    for &slot_idx in pose.draw_order() {
        let Some(slot_data) = skeleton.slots().get(usize::from(slot_idx)) else {
            continue;
        };
        if !pose.is_bone_active(slot_data.bone) {
            continue;
        }
        let Some(slot_state) = pose.slot(slot_idx) else {
            continue;
        };
        let Some(attachment_name) = slot_state.attachment.as_deref() else {
            continue;
        };
        let Some(ResolvedAttachment2D::Mesh {
            vertices,
            indices,
            parent_mesh,
            deform_inherit,
            ..
        }) = pose.resolve_slot_attachment(&skeleton, slot_idx, skin.as_deref(), runtime_skin.as_deref())
        else {
            continue;
        };
        let ffd = resolve_mesh_deform_offsets(
            animator.deform_state(),
            slot_idx,
            attachment_name,
            parent_mesh.as_ref(),
            *deform_inherit,
        );
        if !pose.deform_vertices(slot_data.bone, vertices, ffd, &mut deformed) {
            continue;
        }
        for &[i0, i1, i2] in indices.as_chunks::<3>().0 {
            let (Some(&p0), Some(&p1), Some(&p2)) = (
                deformed.get(usize::from(i0)),
                deformed.get(usize::from(i1)),
                deformed.get(usize::from(i2)),
            ) else {
                continue;
            };
            let (w0, w1, w2) = (
                entity_affine.transform_point2(p0),
                entity_affine.transform_point2(p1),
                entity_affine.transform_point2(p2),
            );
            guides.mesh_edges.push([w0, w1]);
            guides.mesh_edges.push([w1, w2]);
            guides.mesh_edges.push([w2, w0]);
        }
        if let Some(target_bone) = selected_bone {
            for (v_idx, &local_pt) in deformed.iter().enumerate() {
                let w = match vertices {
                    VertexVertices2D::Local(_) => {
                        if slot_data.bone == target_bone {
                            1.0
                        } else {
                            0.0
                        }
                    }
                    VertexVertices2D::Weighted { influences, .. } => influences
                        .vertex(v_idx)
                        .map(|slice| {
                            slice
                                .iter()
                                .filter(|inf| inf.joint == target_bone)
                                .map(|inf| inf.weight)
                                .sum::<f32>()
                        })
                        .unwrap_or(0.0),
                };
                guides
                    .vertex_weights
                    .push((entity_affine.transform_point2(local_pt), w.clamp(0.0, 1.0)));
            }
        }
    }

    Some(guides)
}
