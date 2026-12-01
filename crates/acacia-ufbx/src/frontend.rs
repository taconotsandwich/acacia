//! ufbx scene -> [`ModelDocument`] translation.
//!
//! [`build_document`] walks a ufbx [`Scene`] (already normalized by the importer's
//! [`ufbx::LoadOpts`]: right-handed Y-up target axes, unit scale baked into node
//! transforms, geometry transforms resolved to helper nodes, missing normals
//! generated) and produces the format-neutral [`ModelDocument`] the shared
//! emitter consumes. All FBX-specific decisions live here; the emitter owns the
//! mapping from the document to Acacia assets.
//!
//! Geometry is emitted in its original object space because the importer selects
//! `SpaceConversion::AdjustTransforms` -- the axis/unit conversion is folded into
//! each node's local transform, so vertex positions, normals, and blend-shape
//! deltas are copied through unchanged.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use acacia_asset::AssetRegistryError;
use acacia_core::{AssetId, NodePose3D};
use acacia_model_import::{
    CameraProjection, ColorSpace, MaterialCore, MaterialExt, MaterialPipeline, MaterialSamplers, MaterialTextures,
    ModelAnimation, ModelBoneTrack, ModelCamera, ModelDocument, ModelInfluence, ModelInterpolation, ModelKeyframe,
    ModelLight, ModelMaterial, ModelMesh, ModelMorph, ModelMorphTrack, ModelSkeleton, ModelSkin, ModelTexture,
    NodeAttachment, ResolvedModelImportSettings, SamplerWrap, TextureBinding, TextureSampler, TextureSource,
    clamp_camera_aspect, clamp_camera_far, clamp_camera_fov_deg, clamp_spot_cone_deg, compute_bind_correction,
    effective_color_space,
};
use glam::{Mat4, Quat, Vec3, Vec4};
use ufbx::{
    BakeOpts, BlendChannel, BlendShape, Camera, Light, Material, MaterialMap, Mesh, Node, Scene, Texture, WrapMode,
};

/// Raw bytes for textures ufbx referenced but did not embed, keyed by the ufbx
/// texture `element_id`. OBJ/MTL maps (`map_Kd`, ...) name external image files
/// that ufbx does not read during an in-memory load, so the frontend never sees
/// their content; the OBJ importer resolves and reads them and hands them here so
/// the shared texture path can embed them exactly like a glTF external image.
/// The FBX importer passes an empty map.
pub type ExternalTextures = HashMap<u32, ExternalTexture>;

/// One externally-resolved texture: the encoded image bytes plus the original
/// file name used to choose the emitted sub-asset's extension.
pub struct ExternalTexture {
    pub bytes: Vec<u8>,
    pub suggested_name: Option<String>,
}

/// Translate a normalized ufbx scene into a [`ModelDocument`].
///
/// `diagnostics_name` labels the emitted diagnostics sub-asset (`fbx-import` or
/// `obj-import`). `external_textures` supplies bytes for texture references ufbx
/// could not read itself (see [`ExternalTextures`]).
pub fn build_document(
    scene: &Scene,
    settings: &ResolvedModelImportSettings,
    diagnostics_name: &str,
    external_textures: &ExternalTextures,
) -> Result<ModelDocument, AssetRegistryError> {
    let mut builder = Builder::new(scene, settings, diagnostics_name, external_textures);
    builder.build_materials();
    builder.build_skeleton();
    builder.build_nodes();
    builder.bind_skeleton_nodes();
    builder.build_animations();
    builder.build_diagnostics();
    if let Some(reason) = builder.error {
        Err(AssetRegistryError::Import(reason))
    } else {
        Ok(builder.doc)
    }
}

pub(crate) fn referenced_texture_files(scene: &Scene) -> Vec<String> {
    let mut files: Vec<String> = Vec::new();
    for texture in &scene.textures {
        let reference = texture_reference(texture);
        if !reference.trim().is_empty() {
            files.push(reference);
        }
    }
    files.sort();
    files.dedup();
    files
}

/// Join a (possibly backslash-separated) reference against `base`, passing
/// absolute references through unchanged. Empty references yield `None`. Shared
/// by the OBJ and FBX frontends so texture references resolve to filesystem
/// paths the same way in `import` and in dirty-tracking discovery.
pub fn resolve_relative(base: Option<&Path>, reference: &str) -> Option<PathBuf> {
    let reference = reference.trim().replace('\\', "/");
    if reference.is_empty() {
        return None;
    }
    let path = Path::new(&reference);
    if path.is_absolute() {
        Some(path.to_path_buf())
    } else {
        base.map(|base| base.join(path))
    }
}

struct Builder<'a> {
    scene: &'a Scene,
    settings: &'a ResolvedModelImportSettings,
    /// Diagnostics sub-asset label (`fbx-import` / `obj-import`).
    diagnostics_name: &'a str,
    /// Bytes for texture references ufbx did not embed (OBJ external images).
    external_textures: &'a ExternalTextures,
    error: Option<String>,
    doc: ModelDocument,
    /// ufbx material `element_id` -> `doc.materials` index.
    material_index: HashMap<u32, usize>,
    /// Resolved project asset -> `doc.textures` index.
    texture_by_asset: HashMap<AssetId, usize>,
    /// Embedded ufbx texture `element_id` -> `doc.textures` index.
    texture_by_embedded: HashMap<u32, usize>,
    /// Bone node `element_id` -> skeleton bone index.
    bone_index: HashMap<u32, u16>,
    /// Bone node `element_id` -> the rest transform `build_skeleton` derived from
    /// the bind pose, so `build_nodes` emits the same one for that node.
    bone_rest_transform: HashMap<u32, NodePose3D>,
    /// ufbx node `element_id` -> primary `doc.nodes` index.
    node_index: HashMap<u32, usize>,
    /// ufbx mesh `element_id` -> its per-material split `doc.meshes` indices.
    mesh_cache: HashMap<u32, Vec<usize>>,
    /// ufbx mesh `element_id` -> per-control-point skin influences.
    cp_influences_cache: HashMap<u32, Vec<Vec<(u16, f32)>>>,
    /// ufbx mesh `element_id` -> this mesh's bind pose relative to the skeleton.
    bind_correction_cache: HashMap<u32, Vec<Mat4>>,
}

impl<'a> Builder<'a> {
    fn new(
        scene: &'a Scene,
        settings: &'a ResolvedModelImportSettings,
        diagnostics_name: &'a str,
        external_textures: &'a ExternalTextures,
    ) -> Self {
        Self {
            scene,
            settings,
            diagnostics_name,
            external_textures,
            error: None,
            doc: ModelDocument::default(),
            material_index: HashMap::new(),
            texture_by_asset: HashMap::new(),
            texture_by_embedded: HashMap::new(),
            bone_index: HashMap::new(),
            bone_rest_transform: HashMap::new(),
            node_index: HashMap::new(),
            mesh_cache: HashMap::new(),
            cp_influences_cache: HashMap::new(),
            bind_correction_cache: HashMap::new(),
        }
    }
}

include!("frontend/materials.rs");
include!("frontend/textures.rs");
include!("frontend/skeleton.rs");
include!("frontend/nodes.rs");
include!("frontend/animation.rs");
include!("frontend/mesh_helpers.rs");
include!("frontend/texture_helpers.rs");
#[cfg(test)]
#[path = "tests/frontend/mod.rs"]
mod tests;
