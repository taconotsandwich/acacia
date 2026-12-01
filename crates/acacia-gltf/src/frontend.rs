//! glTF `Document` -> [`ModelDocument`] translation.
//!
//! [`build_document`] walks a parsed glTF [`Document`] (with buffer data already
//! resolved by the importer, plus raw-encoded image bytes) and produces the
//! format-neutral [`ModelDocument`] the shared emitter consumes. All
//! glTF-specific decisions live here; the emitter owns the mapping from the
//! document to Acacia assets, so glTF and FBX imports yield identical structures.
//!
//! Geometry is copied through in its authored object space. glTF is natively
//! right-handed Y-up with +Z forward, which matches Acacia, so no axis
//! conversion is applied. A non-unit import `scale` is folded into the transform
//! of every scene-root node (translation and scale multiplied), mirroring how
//! the FBX importer bakes unit conversion into node transforms.

use std::collections::{HashMap, HashSet};

use acacia_asset::AssetRegistryError;
use acacia_core::{AssetId, NodePose3D};
use acacia_model_import::{
    ColorSpace, CubicSplineMode, MaterialCore, MaterialExt, MaterialPipeline, MaterialSamplers, MaterialTextures,
    ModelAnimation, ModelBoneTrack, ModelCamera, ModelDocument, ModelInfluence, ModelInterpolation, ModelKeyframe,
    ModelLight, ModelMaterial, ModelMesh, ModelMorph, ModelMorphTrack, ModelSkeleton, ModelSkin, ModelTexture,
    NodeAttachment, ResolvedModelImportSettings, SamplerFilter, SamplerWrap, TextureBinding, TextureSampler,
    TextureSource, clamp_camera_aspect, clamp_camera_far, compute_bind_correction, effective_color_space,
};
use glam::{Mat4, Quat, Vec3, Vec4};
use gltf::Document;
use gltf::animation::util::ReadOutputs;
use gltf::animation::{Interpolation, Property};
use gltf::khr_lights_punctual::Kind;
use gltf::mesh::Mode;
use gltf::texture::{MagFilter, MinFilter, WrappingMode};
use serde_json::Value;

type MaterialUvTransform = ([f32; 2], f32, [f32; 2]);

const IDENTITY_MATERIAL_UV_TRANSFORM: MaterialUvTransform = ([0.0, 0.0], 0.0, [1.0, 1.0]);

/// One image resolved by the importer. The bytes are the *raw* encoded image
/// (PNG/JPEG/...) exactly as authored -- never decoded -- so the emitter's
/// texture encoder can transcode from the original source.
pub(crate) struct ResolvedImage {
    /// The original texture reference (URI) used to match configured texture
    /// overrides. Empty for buffer-view (embedded) and data-URI images.
    pub(crate) reference: String,
    /// Raw encoded image bytes. Empty when the image could not be resolved.
    pub(crate) bytes: Vec<u8>,
    /// A file-name hint used to pick the output extension.
    pub(crate) suggested_name: Option<String>,
}

/// Translate a parsed glTF document into a [`ModelDocument`].
pub(crate) fn build_document(
    document: &Document,
    buffers: &[gltf::buffer::Data],
    images: &[ResolvedImage],
    settings: &ResolvedModelImportSettings,
) -> Result<ModelDocument, AssetRegistryError> {
    let mut builder = Builder::new(document, buffers, images, settings);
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

struct Builder<'a> {
    document: &'a Document,
    buffers: &'a [gltf::buffer::Data],
    images: &'a [ResolvedImage],
    settings: &'a ResolvedModelImportSettings,
    error: Option<String>,
    doc: ModelDocument,
    /// glTF node indices in scene DFS pre-order (default scene first). Parents
    /// always precede their children.
    scene_order: Vec<usize>,
    /// child glTF node index -> parent glTF node index.
    node_parent: HashMap<usize, usize>,
    /// glTF material index -> `doc.materials` index.
    material_index: HashMap<usize, usize>,
    /// `doc.materials` index of the lazily created default material.
    default_material: Option<usize>,
    /// Resolved project asset -> `doc.textures` index.
    texture_by_asset: HashMap<AssetId, usize>,
    /// glTF texture index -> (`doc.textures` index, recorded color space).
    texture_by_gltf: HashMap<usize, (usize, ColorSpace)>,
    /// glTF node index -> skeleton bone index.
    bone_index: HashMap<usize, u16>,
    /// glTF node index -> primary `doc.nodes` index.
    node_index: HashMap<usize, usize>,
    /// (glTF mesh index, skin index) -> its per-primitive `doc.meshes` indices.
    mesh_cache: HashMap<(usize, Option<usize>), Vec<usize>>,
    /// glTF skin index -> that skin's bind pose relative to the skeleton's.
    bind_correction_cache: HashMap<usize, Vec<Mat4>>,
    diagnostics: Vec<String>,
}

impl<'a> Builder<'a> {
    fn new(
        document: &'a Document,
        buffers: &'a [gltf::buffer::Data],
        images: &'a [ResolvedImage],
        settings: &'a ResolvedModelImportSettings,
    ) -> Self {
        let scene_order = compute_scene_order(document);
        let mut node_parent = HashMap::new();
        for node in document.nodes() {
            for child in node.children() {
                node_parent.insert(child.index(), node.index());
            }
        }
        Self {
            document,
            buffers,
            images,
            settings,
            error: None,
            doc: ModelDocument::default(),
            scene_order,
            node_parent,
            material_index: HashMap::new(),
            default_material: None,
            texture_by_asset: HashMap::new(),
            texture_by_gltf: HashMap::new(),
            bone_index: HashMap::new(),
            node_index: HashMap::new(),
            mesh_cache: HashMap::new(),
            bind_correction_cache: HashMap::new(),
            diagnostics: Vec::new(),
        }
    }
}

include!("frontend/materials.rs");
include!("frontend/textures.rs");
include!("frontend/skeleton.rs");
include!("frontend/nodes.rs");
include!("frontend/animation_build.rs");
include!("frontend/animation_sampling.rs");
include!("frontend/helpers.rs");
#[cfg(test)]
#[path = "tests/frontend/mod.rs"]
mod tests;
