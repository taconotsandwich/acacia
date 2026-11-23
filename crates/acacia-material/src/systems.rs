use std::collections::HashSet;
use std::sync::Arc;

use acacia_core::{Entity, MaterialPipelineKind};
use acacia_ecs::system::param::{Query, Res, ResMut};
use acacia_ecs::{Active, RenderLayers, WorldTransform3D};
use acacia_gpu::{
    BindGroupStore, BufferStore, FrameUploadBatch, GpuBindGroupId, GpuBufferId, GpuDevice, GpuRenderPipelineId,
    PipelineCache, SamplerCache, ShaderModuleStore, TextureStore,
};
use acacia_render::RenderTargetSettings;
use acacia_render::camera::{CameraClearMode, CameraRenderType, CameraViewport, CurrentRenderView};
use acacia_render3d::components::{BillboardQuadGpuMesh, BillboardRenderer, MeshFilter, MeshRenderer};
use acacia_render3d::gpu_mesh::GpuMesh;
use acacia_render3d::visibility::{VisibilityBitset3D, bounding_sphere, render_bounding_sphere};
use acacia_render3d::{
    Camera3D, CameraOverlayStack, ExclusiveCamera3D, InstanceTable, LodCrossfade, LodIndex, MaterialId, MeshGpuStore,
    MeshVertexOverrideStore, SkinnedMeshGpuStore, SkinnedMeshRenderer,
};
use acacia_shader::ShaderVariantCache;
use glam::{Mat4, Vec2, Vec3};

use crate::camera_uniforms::{CameraUniformBuffer, CameraUniforms};
use crate::draw::{
    AuthoredDrawCommand, DefaultMaterialBindGroups, DrawCommand, DrawLists, DrawShader, MaterialBindGroupStore,
    MaterialPassBindGroups, ObjectMaterialStore,
};
use crate::material::{MaterialPassInfo, MaterialPassMask, MaterialStore};
use crate::project_material::{AuthoredMaterialGpuStore, AuthoredMaterialPipelines, AuthoredMaterialStore};
use crate::shader_graph::{GraphPipelineLayouts, ShaderGraphMaterial, prepare_graph_pipeline};
use crate::sort_key::SortKey;
use acacia_core::AlphaMode;

mod camera_collection;
mod camera_jobs;
pub(crate) mod camera_preparation;
mod collection;
mod draw_collection;
mod draw_preparation;
mod frame_plan;
pub(crate) use frame_plan::register_camera_3d_frame;
mod material_assets;
mod material_layouts;
mod probe_capture;
pub(crate) use probe_capture::{ProbeFace, plan_probe_face, render_probe_face, with_probe_capture_state};
mod static_instance_draws;

pub(crate) use static_instance_draws::prepare_instance_table;
use static_instance_draws::{StaticDrawResources, collect_static_instance_draws};

use camera_collection::collect_draw_lists_for_camera;
use camera_jobs::*;
use camera_preparation::*;
use collection::*;
use draw_preparation::*;

pub use camera_preparation::upload_output_camera_uniforms;
#[cfg(test)]
pub(crate) use draw_collection::resolved_entity_lod;
pub use draw_collection::{collect_draw_lists, prepare_camera_uniforms};
pub(crate) use material_assets::sync_loaded_authored_materials;
pub use material_assets::sync_referenced_material_assets;
pub(crate) use material_layouts::{PublishedMaterials, publish_material_layouts};

pub(crate) fn warm_outputs(world: &acacia_ecs::World) -> Vec<acacia_render::RenderOutputDescriptor> {
    let mut outputs = Vec::new();
    world.query_each::<(Entity, &Camera3D), acacia_ecs::IncludeInactive, ()>(|(_, (entity, camera))| {
        let transform = world
            .get_component::<WorldTransform3D>(entity)
            .map(|transform| *transform)
            .unwrap_or_default();
        let settings = camera_settings(world, entity, camera);
        let view =
            acacia_render3d::current_render_view_from_camera_3d(entity, camera, &transform, settings.target_texture);
        let job = CameraRenderJob {
            entity,
            camera: camera.clone(),
            transform,
            settings,
            zone_query: None,
            zone_anchor: None,
            is_main: true,
        };
        outputs.push(job.render_output(Some(view)));
    });
    if outputs.is_empty() {
        outputs.push(active_camera_settings(world).render_output(None, true, None));
    }
    outputs
}

#[cfg(test)]
#[path = "tests/systems/camera_job_tests/mod.rs"]
mod camera_job_tests;
#[cfg(test)]
#[path = "tests/systems/camera_renderer_tests/mod.rs"]
mod camera_renderer_tests;
#[cfg(test)]
#[path = "tests/systems/mod.rs"]
mod tests;

#[cfg(test)]
#[path = "tests/systems/camera_zone_tests.rs"]
mod camera_zone_tests;
