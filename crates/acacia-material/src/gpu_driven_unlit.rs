//! Production "unlit batch builder" + live wiring for the GPU-driven unlit
//! forward pass.
//!
//! The homogeneous (#4), multi-mesh (#5), and bindless (#15) GPU-driven draw
//! branches already live in [`crate::features::OpaqueUnlitFeature`]; they fire
//! when the opt-in resources ([`GpuDrivenDraw`], [`BindlessDraw`],
//! [`acacia_render3d::MultiBatchArgs`], [`BindlessTextures`]) are present and the
//! GPU culling buffers exist in the graph. What was missing was a *producer*:
//! something that takes a real scene's visible unlit draws and populates those
//! inputs. This module is that producer, in two layers:
//!
//! * [`build_unlit_batches`] — the pure batch builder (slice 1): given a set of
//!   [`UnlitBatchInput`]s it concatenates geometry, builds the per-instance /
//!   bindless / indirect-args resources, and reports the cull parameters.
//! * [`build_gpu_driven_unlit_batches`] + [`UnlitGpuCullFeature`] — the live
//!   wiring (slices 2 + 3): a PreRender system gathers the frame's visible unlit
//!   opaque draws from the real ECS world, runs [`build_unlit_batches`] (which
//!   partitions them into eligible batches + ineligible leftovers), publishes
//!   the resources (gated default-on via [`GpuDrivenUnlitConfig`]), and removes
//!   only the eligible commands from `draw_lists.unlit` so the ineligible ones
//!   stay on the legacy path; the feature schedules the frustum-only cull when
//!   those resources exist. The eligible draws then go GPU-driven while the
//!   ineligible "leftovers" render via the legacy loop **in the same unlit
//!   forward pass** (slice 3 coexistence). When nothing is eligible (or routing
//!   is disabled) the producer publishes nothing and leaves the whole list, so
//!   the legacy unlit pipeline stays byte-for-byte identical.
//!
//! [`build_unlit_batches`] groups the eligible visible unlit opaque draws by
//! `(mesh asset id, material albedo texture)` and, for each distinct
//! `(mesh, material)` batch, builds:
//!
//! * a unified vertex buffer + unified index buffer concatenating the batch
//!   meshes' geometry (sourced from the per-mesh GPU buffers), recording each
//!   batch's `base_vertex` / `first_index` / `index_count`;
//! * a per-batch [`InstanceData`] record set where each instance's `mesh_id`
//!   is its *batch index* (so the multi-batch cull routes it to the right
//!   sub-draw) and `material_id` is its *bindless slot* (so the bindless
//!   fragment shader samples the right albedo);
//! * the [`MultiBatchArgs`] template (per-batch `index_count` / `first_index` /
//!   `base_vertex`, plus `first_instance = batch * max_per_batch` so the
//!   per-batch `visible_indices` segments never overlap);
//! * a [`BindlessTextures`] registry holding each distinct material's albedo at
//!   its bindless slot, rebuilt against a white fallback.
//!
//! The result ([`UnlitBatches`]) carries those resources plus the per-batch
//! culling parameters ([`acacia_render3d::MultiBatchCull`]) the caller feeds to a
//! frustum-only [`acacia_render3d::gpu_cull::GpuCullFeature`]. Inserting the
//! returned resources into the world and scheduling that cull feature makes the
//! existing GPU-driven draw branch fire and reproduce the legacy image.
//!
//! Eligibility is intentionally narrow for slice 1: only **opaque** unlit draws
//! whose mesh uses the [`MeshVertexAttributes::PositionNormalUv`] layout the unlit
//! pipeline's vertex buffer expects, and whose albedo texture handle is known,
//! are batched. Everything else is reported back in
//! [`UnlitBatches::ineligible`] so the caller can leave those commands in the
//! legacy unlit draw list. With nothing eligible the builder returns `None` and
//! the caller runs the pure legacy path.

use acacia_ecs::{GlobalTransform3D, Resource, World};
use acacia_gpu::{BufferStore, GpuBufferId, GpuDevice, GpuTextureId, TextureStore};
use acacia_mesh::{MeshVertexAttributes, SURFACE_VERTEX_STRIDE};
use acacia_render::feature::RenderFeature;
use acacia_render::graph::RenderGraph;
use acacia_render3d::components::{MeshFilter3D, MeshRenderer3D};
use acacia_render3d::gpu_cull::{GpuCullFeature, MultiBatchCull};
use acacia_render3d::gpu_mesh::GpuMesh;
use acacia_render3d::lod::{LodCrossfade, LodIndex};
use acacia_render3d::visibility::{VisibilityBitset3D, bounding_sphere};
use acacia_render3d::{
    DrawIndexedIndirectArgs, InstanceBuffer, InstanceData, MeshGpuStore, MeshVertexOverrideStore, MultiBatchArgs,
};
use glam::Mat4;
use std::collections::{HashMap, HashSet};
use std::hash::Hash;

use acacia_core::MaterialPipelineKind;

use crate::bindless::{BindlessTextures, MaterialParams};
use crate::draw::{
    BindlessDraw, DefaultMaterialBindGroups, DrawLists, GpuDrivenDraw, MaterialBindGroupStore, MultiBatchDraw,
};
use acacia_render::material::TextureSampler;

use crate::material::{AlphaMode, MaterialStore};
use crate::unlit::UnlitMaterial;

mod builder;
mod live;

use builder::DedupIndex;
pub(crate) use builder::build_batch_resources;
pub use builder::{GpuDrivenUnlitConfig, UnlitBatchInput, UnlitBatches, build_unlit_batches};
#[cfg(test)]
pub(crate) use live::tests::material_draw_world;
pub use live::{BindlessInstanceSlots, UnlitGpuCullFeature, UnlitGpuDrivenState, build_gpu_driven_unlit_batches};
pub(crate) use live::{
    ResolvedBatchMaterial, build_eligible_entity_indices, build_gpu_cull_feature, gather_live_material_draws,
    has_live_gpu_driven_resources,
};
