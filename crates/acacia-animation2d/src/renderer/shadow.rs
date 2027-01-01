//! [`SkeletonShadowCaster`] component, 2D convex-hull builder, and optional
//! `lighting-2d` synchronization into `acacia_light2d::GeneratedShadowOccluders2D`.

use acacia_core::engine::{ToGlam, glam_slice};
#[cfg(feature = "lighting-2d")]
use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::Component;
#[cfg(feature = "lighting-2d")]
use acacia_ecs::{Active, World};
#[cfg(feature = "lighting-2d")]
use acacia_loader::AssetServer;
use glam::Vec2;

#[cfg(feature = "lighting-2d")]
use crate::renderer::SkeletonRenderer;
#[cfg(feature = "lighting-2d")]
use crate::renderer::batch::resolve_asset_arc;
use crate::renderer::batch::resolve_mesh_deform_offsets;
#[cfg(feature = "lighting-2d")]
use crate::skeletal_animator::Animator2D;
#[cfg(feature = "lighting-2d")]
use crate::skeleton::RuntimeSkinTable2D;
use crate::skeleton::{ResolvedAttachment2D, RuntimeSkinData2D, Skeleton2D, SkeletonClipper2D, SkeletonPose2D, Skin2D};
use crate::tracks::DeformState2D;

const HULL_EPSILON: f32 = 1e-6;
const QUAD_INDICES: [u16; 6] = [0, 1, 2, 0, 2, 3];
const QUAD_DUMMY_UVS: [Vec2; 4] = [Vec2::ZERO; 4];

/// Schedule set name for [`sync_skeleton_shadow_caster_system`] in
/// `Phase::PreRender`, ordered before `acacia-light2d`'s `"PrepareShadow2DFrame"`.
pub const SYNC_SKELETON_SHADOW_CASTER_2D_SET: &str = "SyncSkeletonShadowCaster2D";

/// Source key identifying 2D skeletal polygons inside
/// [`acacia_light2d::GeneratedShadowOccluders2D`].
#[cfg(feature = "lighting-2d")]
pub const SKELETON_SHADOW_OCCLUDER_SOURCE: &str = "acacia::skeleton2d";

/// Synchronizes a 2D skeletal pose into an entity-local shadow occluder polygon
/// for `Light2D` point lights.
///
/// When `source_slot` is empty, builds the 2D convex hull over all visible
/// deformed `Region` and `Mesh` attachments; when `source_slot` names a slot,
/// uses that slot's active deformed `BoundingBox` polygon (supporting concave
/// shadow silhouettes).
#[derive(Debug, Clone, Default, PartialEq, Eq, Component, acacia_node::NodeComponent)]
#[node_component(
    key = "acacia.animation.SkeletonShadowCaster",
    icon = acacia_node::EditorIcons::MOON,
    category = Rendering,
    dimension = Requires2D
)]
#[component(enableable)]
pub struct SkeletonShadowCaster {
    #[node_component(rename = "SourceSlot", display = "Source Slot")]
    pub(crate) source_slot: String,
}

impl SkeletonShadowCaster {
    #[cfg(all(test, feature = "lighting-2d"))]
    pub(crate) const fn new() -> Self {
        Self {
            source_slot: String::new(),
        }
    }

    #[cfg(test)]
    pub(crate) fn from_slot(slot_name: impl Into<String>) -> Self {
        Self {
            source_slot: slot_name.into(),
        }
    }

    pub fn source_slot(&self) -> Option<&str> {
        (!self.source_slot.is_empty()).then_some(self.source_slot.as_str())
    }

    pub fn set_source_slot(&mut self, slot_name: Option<&str>) {
        self.source_slot.clear();
        if let Some(name) = slot_name {
            self.source_slot.push_str(name);
        }
    }

    #[must_use]
    pub fn with_source_slot(mut self, slot_name: Option<&str>) -> Self {
        self.set_source_slot(slot_name);
        self
    }
}

/// Computes the 2D counterclockwise convex hull of `points` into `out` using
/// Andrew's monotone chain. Degenerate sets with fewer than 3 non-collinear
/// finite points clear `out`.
pub fn compute_convex_hull_2d(points: &[Vec2], out: &mut Vec<Vec2>) {
    out.clear();
    let mut sorted: Vec<Vec2> = points.iter().copied().filter(|p| p.is_finite()).collect();
    if sorted.len() < 3 {
        return;
    }
    sorted.sort_unstable_by(|a, b| a.x.total_cmp(&b.x).then_with(|| a.y.total_cmp(&b.y)));
    sorted.dedup_by(|a, b| (*a - *b).length_squared() <= HULL_EPSILON * HULL_EPSILON);
    if sorted.len() < 3 {
        return;
    }

    let mut lower: Vec<Vec2> = Vec::with_capacity(sorted.len());
    for &p in &sorted {
        while lower.len() >= 2 {
            let a = lower[lower.len() - 2];
            let b = lower[lower.len() - 1];
            if (b - a).perp_dot(p - a) <= HULL_EPSILON {
                lower.pop();
            } else {
                break;
            }
        }
        lower.push(p);
    }

    let mut upper: Vec<Vec2> = Vec::with_capacity(sorted.len());
    for &p in sorted.iter().rev() {
        while upper.len() >= 2 {
            let a = upper[upper.len() - 2];
            let b = upper[upper.len() - 1];
            if (b - a).perp_dot(p - a) <= HULL_EPSILON {
                upper.pop();
            } else {
                break;
            }
        }
        upper.push(p);
    }

    lower.pop();
    upper.pop();
    lower.extend(upper);
    if lower.len() >= 3 {
        *out = lower;
    }
}

/// Evaluates the entity-local shadow polygon for `pose` according to `caster`.
pub fn compute_skeleton_shadow_polygon_2d(
    caster: &SkeletonShadowCaster,
    skeleton: &Skeleton2D,
    pose: &SkeletonPose2D,
    deform_state: &DeformState2D,
    skin: Option<&Skin2D>,
    runtime_skin: Option<&RuntimeSkinData2D>,
    out_polygon: &mut Vec<Vec2>,
) {
    out_polygon.clear();

    if let Some(slot_name) = caster.source_slot() {
        let Some(slot_idx) = skeleton.slot_index(slot_name) else {
            return;
        };
        let Some(slot_data) = skeleton.slots().get(usize::from(slot_idx)) else {
            return;
        };
        if !pose.is_bone_active(slot_data.bone) {
            return;
        }
        let Some(att_name) = pose.slot(slot_idx).and_then(|s| s.attachment.as_deref()) else {
            return;
        };
        let Some(ResolvedAttachment2D::BoundingBox(bbox)) =
            pose.resolve_slot_attachment(skeleton, slot_idx, skin, runtime_skin)
        else {
            return;
        };
        let offsets = deform_state.offsets(slot_idx, att_name);
        if !pose.deform_vertices(slot_data.bone, &bbox.vertices, offsets, out_polygon) || out_polygon.len() < 3 {
            out_polygon.clear();
        }
        return;
    }

    let mut clipper = SkeletonClipper2D::new();
    let mut deformed = Vec::new();
    let mut clipped_pos = Vec::new();
    let mut clipped_uvs = Vec::new();
    let mut clipped_idx = Vec::new();
    let mut hull_candidates = Vec::new();

    for &slot_idx in pose.draw_order() {
        let Some(slot_data) = skeleton.slots().get(usize::from(slot_idx)) else {
            continue;
        };
        if !pose.is_bone_active(slot_data.bone) {
            clipper.finish_slot(slot_idx);
            continue;
        }
        let Some(slot_state) = pose.slot(slot_idx) else {
            clipper.finish_slot(slot_idx);
            continue;
        };
        let Some(att_name) = slot_state.attachment.as_deref() else {
            clipper.finish_slot(slot_idx);
            continue;
        };
        let Some(attachment) = pose.resolve_slot_attachment(skeleton, slot_idx, skin, runtime_skin) else {
            clipper.finish_slot(slot_idx);
            continue;
        };

        match attachment {
            ResolvedAttachment2D::Clipping(clip) => {
                let offsets = deform_state.offsets(slot_idx, att_name);
                if pose.deform_vertices(slot_data.bone, &clip.vertices, offsets, &mut deformed) {
                    let _ = clipper.begin_clip(&deformed, clip.end_slot);
                }
            }
            ResolvedAttachment2D::Region {
                offset,
                rotation,
                scale,
                size,
                color,
                ..
            } => {
                if slot_state.color.a() * color.a() > 0.0
                    && let Some(quad) = pose.compute_region_quad(
                        slot_data.bone,
                        offset.to_glam(),
                        *rotation,
                        scale.to_glam(),
                        size.to_glam(),
                    )
                {
                    if clipper.is_active() {
                        clipper.clip_triangles(
                            &quad,
                            &QUAD_DUMMY_UVS,
                            &QUAD_INDICES,
                            &mut clipped_pos,
                            &mut clipped_uvs,
                            &mut clipped_idx,
                        );
                        hull_candidates.extend_from_slice(&clipped_pos);
                    } else {
                        hull_candidates.extend_from_slice(&quad);
                    }
                }
            }
            ResolvedAttachment2D::Mesh {
                uvs,
                vertices,
                indices,
                color,
                parent_mesh,
                deform_inherit,
                ..
            } => {
                if slot_state.color.a() * color.a() > 0.0 {
                    let ffd = resolve_mesh_deform_offsets(
                        deform_state,
                        slot_idx,
                        att_name,
                        parent_mesh.as_ref(),
                        *deform_inherit,
                    );
                    if pose.deform_vertices(slot_data.bone, vertices, ffd, &mut deformed) {
                        if clipper.is_active() {
                            clipper.clip_triangles(
                                &deformed,
                                glam_slice(uvs),
                                indices,
                                &mut clipped_pos,
                                &mut clipped_uvs,
                                &mut clipped_idx,
                            );
                            hull_candidates.extend_from_slice(&clipped_pos);
                        } else {
                            hull_candidates.extend_from_slice(&deformed);
                        }
                    }
                }
            }
            ResolvedAttachment2D::BoundingBox(_) | ResolvedAttachment2D::Path(_) | ResolvedAttachment2D::Point(_) => {}
        }

        clipper.finish_slot(slot_idx);
    }

    compute_convex_hull_2d(&hull_candidates, out_polygon);
}

#[cfg(feature = "lighting-2d")]
#[expect(
    clippy::disallowed_methods,
    reason = "checks whether a present SkeletonRenderer is disabled so hidden skeletons cast no shadow"
)]
fn is_skeleton_hidden(world: &World, entity: Entity, active_renderer: Option<&SkeletonRenderer>) -> bool {
    if let Some(renderer) = active_renderer {
        return !renderer.is_visible();
    }
    let renderer_tid = ComponentTypeId::of::<SkeletonRenderer>();
    world.component_is_enableable(renderer_tid)
        && world.get_component::<SkeletonRenderer>(entity).is_some()
        && !world.is_component_enabled::<SkeletonRenderer>(entity)
}

#[cfg(feature = "lighting-2d")]
pub fn sync_skeleton_shadow_caster_system(world: &mut World) {
    let mut occluders: Vec<(Entity, Vec<Vec2>)> = Vec::new();
    {
        let server = world.get_resource::<AssetServer>();
        let runtime_skins = world.get_resource::<RuntimeSkinTable2D>();

        world.query_each::<(Entity, &Animator2D, &SkeletonShadowCaster, Option<&SkeletonRenderer>), Active, ()>(
            |(entity, animator, caster, active_renderer)| {
                if is_skeleton_hidden(world, entity, active_renderer) {
                    return;
                }
                let Some(skeleton) = resolve_asset_arc(animator.skeleton(), server.as_deref()) else {
                    return;
                };
                let skin = resolve_asset_arc(animator.skin(), server.as_deref());
                let runtime_skin = runtime_skins
                    .as_deref()
                    .and_then(|table| table.get(animator.runtime_skin()));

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

                let mut polygon = Vec::new();
                compute_skeleton_shadow_polygon_2d(
                    caster,
                    &skeleton,
                    pose,
                    animator.deform_state(),
                    skin.as_deref(),
                    runtime_skin.as_deref(),
                    &mut polygon,
                );
                if polygon.len() >= 3 {
                    occluders.push((entity, polygon));
                }
            },
        );
    }

    occluders.sort_by_key(|(entity, _)| *entity);

    let unchanged = world
        .get_resource::<acacia_light2d::GeneratedShadowOccluders2D>()
        .is_some_and(|existing| existing.source(SKELETON_SHADOW_OCCLUDER_SOURCE) == occluders.as_slice());
    if unchanged {
        return;
    }

    if world
        .get_resource::<acacia_light2d::GeneratedShadowOccluders2D>()
        .is_some()
    {
        world
            .resource_mut::<acacia_light2d::GeneratedShadowOccluders2D>()
            .set_source(SKELETON_SHADOW_OCCLUDER_SOURCE, occluders);
    } else if !occluders.is_empty() {
        let mut generated = acacia_light2d::GeneratedShadowOccluders2D::new();
        generated.set_source(SKELETON_SHADOW_OCCLUDER_SOURCE, occluders);
        world.insert_resource(generated);
    }
}
