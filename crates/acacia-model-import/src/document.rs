//! Format-neutral model intermediate representation.
//!
//! Every format frontend (FBX, glTF, ...) parses its source into a
//! [`ModelDocument`] and hands it to [`crate::emit::emit_model`]. The IR carries
//! exactly the data the shared emitter needs to reproduce the full FBX asset
//! set plus the campaign's material-extension surface; it deliberately holds no
//! format-specific state.

use acacia_core::AssetId;
use glam::{Mat4, Quat, Vec3};

/// The parsed contents of one model file, ready for emission.
///
/// Index-based cross references (`ModelMesh::material_slot`, `skin`,
/// `morph_targets`, `NodeAttachment::Mesh`) point into the sibling collections
/// on this document. The frontend is responsible for ordering `nodes`,
/// `meshes`, `materials`, and `textures` in first-encounter order so the
/// emitter's `mesh/{i}`, `material/{i}`, and `texture/{i}` fragment numbering
/// stays stable.
#[derive(Debug, Clone, Default)]
pub struct ModelDocument {
    /// Scene graph. The emitter synthesizes a root node above these.
    pub nodes: Vec<ModelNode>,
    pub meshes: Vec<ModelMesh>,
    pub materials: Vec<ModelMaterial>,
    pub textures: Vec<ModelTexture>,
    /// A single shared skeleton, if the model is rigged.
    pub skeleton: Option<ModelSkeleton>,
    /// Per-mesh skins, referenced by index from [`ModelMesh::skin`].
    pub skins: Vec<ModelSkin>,
    pub animations: Vec<ModelAnimation>,
    /// Morph targets, referenced by index from [`ModelMesh::morph_targets`].
    pub morphs: Vec<ModelMorph>,
    /// Import warnings emitted as a single `Text` sub-asset.
    pub diagnostics: Vec<String>,
    /// Frontend identifier woven into the diagnostics fragment name
    /// (`diagnostics/{name}.txt`). FBX uses `fbx-import` to preserve its
    /// existing byte-stable fragment string.
    pub diagnostics_name: String,
}

impl ModelDocument {
    /// `nodes[index]`'s transform accumulated up its `parent` chain.
    ///
    /// The frontends are only asked to order nodes in first-encounter order, so
    /// a parent may follow its child; the chain is walked through `parent`
    /// links rather than assumed. A malformed document that loops back on
    /// itself stops after one hop per node instead of spinning.
    pub fn node_world_matrix(&self, index: usize) -> Mat4 {
        let mut chain: Vec<usize> = Vec::new();
        let mut next = Some(index);
        while let Some(current) = next {
            let Some(node) = self.nodes.get(current) else {
                break;
            };
            chain.push(current);
            if chain.len() > self.nodes.len() {
                break;
            }
            next = node.parent;
        }
        let mut world = Mat4::IDENTITY;
        for &node in chain.iter().rev() {
            world *= self.nodes[node].transform.to_mat4();
        }
        world
    }

    /// One [`ModelSkin::node_bind_inverse`] per entry in `skins`, taken from the
    /// node that carries each skinned mesh.
    ///
    /// Resolved from the emitted nodes rather than any frontend's native
    /// matrices so it cancels exactly what the runtime accumulates, including
    /// per-frontend scale folding; one implementation therefore serves every
    /// frontend. A skin no node carries keeps whatever the frontend declared on
    /// [`ModelSkin::node_bind_inverse`], and a skin several nodes carry resolves
    /// against the first of them.
    pub fn skin_node_bind_inverses(&self) -> Vec<Mat4> {
        let mut inverses: Vec<Mat4> = self
            .skins
            .iter()
            .map(|skin| skin.node_bind_inverse)
            .collect();
        let mut claimed = vec![false; self.skins.len()];
        for index in 0..self.nodes.len() {
            let NodeAttachment::Mesh { mesh } = &self.nodes[index].attachment else {
                continue;
            };
            let Some(skin) = self.meshes.get(*mesh).and_then(|mesh| mesh.skin) else {
                continue;
            };
            if claimed.get(skin).copied().unwrap_or(true) {
                continue;
            }
            claimed[skin] = true;
            inverses[skin] = self.node_world_matrix(index).inverse();
        }
        inverses
    }
}

/// A local transform expressed as translation / rotation / scale.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ModelTransform {
    pub position: [f32; 3],
    pub rotation: [f32; 4],
    pub scale: [f32; 3],
}

impl Default for ModelTransform {
    fn default() -> Self {
        Self {
            position: [0.0, 0.0, 0.0],
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0, 1.0, 1.0],
        }
    }
}

impl ModelTransform {
    pub fn to_mat4(self) -> Mat4 {
        Mat4::from_scale_rotation_translation(
            Vec3::from(self.scale),
            Quat::from_array(self.rotation),
            Vec3::from(self.position),
        )
    }
}

/// One node in the scene graph.
#[derive(Debug, Clone)]
pub struct ModelNode {
    pub name: String,
    /// Stable identifier for the node's deterministic UUID. Must be unique
    /// within the document; the emitter feeds it through `stable_node_uuid`.
    pub stable_key: String,
    pub transform: ModelTransform,
    /// Index into [`ModelDocument::nodes`] of this node's parent, or `None`
    /// to parent under the synthesized root.
    pub parent: Option<usize>,
    pub attachment: NodeAttachment,
}

/// What a node renders, if anything. Skeleton/bone nodes carry
/// [`NodeAttachment::None`]: FBX emits no component for them, so they appear as
/// plain transform nodes.
#[derive(Debug, Clone)]
pub enum NodeAttachment {
    None,
    /// Renders [`ModelDocument::meshes`]`[mesh]`.
    Mesh {
        mesh: usize,
    },
    Camera(ModelCamera),
    Light(ModelLight),
}

#[derive(Debug, Clone, Copy)]
pub struct ModelCamera {
    pub projection: CameraProjection,
    pub fov: f32,
    pub aspect: f32,
    pub orthographic_size: f32,
    pub near: f32,
    pub far: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CameraProjection {
    Perspective,
    Orthographic,
}

impl CameraProjection {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            CameraProjection::Perspective => "Perspective",
            CameraProjection::Orthographic => "Orthographic",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub enum ModelLight {
    Directional {
        color: [f32; 3],
        intensity: f32,
    },
    Point {
        color: [f32; 3],
        intensity: f32,
        range: f32,
    },
    Spot {
        color: [f32; 3],
        intensity: f32,
        range: f32,
        inner_angle: f32,
        outer_angle: f32,
    },
}

/// Raw geometry for one mesh. Vertex format, bounds, and (absent) tangents are
/// derived by the emitter, matching the current importers.
#[derive(Debug, Clone, Default)]
pub struct ModelMesh {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    /// UV channels. The first is the primary UV set; all are preserved.
    pub uv_sets: Vec<Vec<[f32; 2]>>,
    pub colors: Vec<[f32; 4]>,
    /// Optional precomputed tangents. When empty the emitter generates them.
    pub tangents: Vec<[f32; 4]>,
    pub indices: Vec<u32>,
    /// Index into [`ModelDocument::materials`].
    pub material_slot: Option<usize>,
    /// Index into [`ModelDocument::skins`].
    pub skin: Option<usize>,
    /// Indices into [`ModelDocument::morphs`].
    pub morph_targets: Vec<usize>,
}

/// Which rendering pipeline a material targets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MaterialPipeline {
    Pbr,
    Unlit,
    Stylized,
}

impl MaterialPipeline {
    /// The one type name a material of this pipeline carries. It is written as
    /// the `type = "..."` header of the `.acaciadata` envelope and reported as
    /// the emitted sub-asset's catalog type name. The runtime hydrates
    /// materials by the catalog name and the editor dispatches on the header,
    /// so those are the same string and a new pipeline has nowhere to disagree
    /// with itself.
    pub fn type_name(self) -> &'static str {
        match self {
            MaterialPipeline::Pbr => "acacia.material.pbrmaterial",
            MaterialPipeline::Unlit => "acacia.material.unlitmaterial",
            MaterialPipeline::Stylized => "acacia.material.stylizedmaterial",
        }
    }
}

/// A material and every parameter the emitter may write.
#[derive(Debug, Clone)]
pub struct ModelMaterial {
    /// Shared surface parameters written for every pipeline.
    pub base_color: [f32; 4],
    /// `"opaque"`, `"blend"`, or `"cutoff:<threshold>"`.
    pub alpha_mode: String,
    pub tiling: [f32; 2],
    pub offset: [f32; 2],
    /// Pipeline-specific core parameters.
    pub core: MaterialCore,
    pub textures: MaterialTextures,
    pub ext: MaterialExt,
}

impl ModelMaterial {
    pub fn pipeline(&self) -> MaterialPipeline {
        match self.core {
            MaterialCore::Pbr { .. } => MaterialPipeline::Pbr,
            MaterialCore::Unlit => MaterialPipeline::Unlit,
            MaterialCore::Stylized { .. } => MaterialPipeline::Stylized,
        }
    }
}

impl Default for ModelMaterial {
    fn default() -> Self {
        Self {
            base_color: [0.8, 0.8, 0.8, 1.0],
            alpha_mode: "opaque".to_string(),
            tiling: [1.0, 1.0],
            offset: [0.0, 0.0],
            core: MaterialCore::Pbr {
                metallic: 0.0,
                roughness: 0.5,
                emissive_color: [0.0, 0.0, 0.0],
            },
            textures: MaterialTextures::default(),
            ext: MaterialExt::default(),
        }
    }
}

/// Pipeline-specific always-written core parameters.
#[derive(Debug, Clone)]
pub enum MaterialCore {
    Pbr {
        metallic: f32,
        roughness: f32,
        emissive_color: [f32; 3],
    },
    Unlit,
    Stylized {
        shade_color: [f32; 4],
        rim_color: [f32; 4],
        outline_color: [f32; 4],
        shadow_strength: f32,
        shadow_threshold: f32,
        shadow_softness: f32,
        matcap_strength: f32,
        rim_strength: f32,
        rim_width: f32,
        outline_width: f32,
    },
}

/// A texture slot binding into [`ModelDocument::textures`].
#[derive(Debug, Clone)]
pub enum TextureBinding {
    /// Index into [`ModelDocument::textures`].
    Texture(usize),
}

/// Standard material texture slots. `None` slots are omitted from output.
#[derive(Debug, Clone, Default)]
pub struct MaterialTextures {
    pub albedo: Option<TextureBinding>,
    pub normal: Option<TextureBinding>,
    pub metallic_roughness: Option<TextureBinding>,
    pub occlusion: Option<TextureBinding>,
    pub emissive: Option<TextureBinding>,
    pub alpha: Option<TextureBinding>,
    pub shade: Option<TextureBinding>,
    pub shade_mask: Option<TextureBinding>,
    pub matcap: Option<TextureBinding>,
    pub matcap_mask: Option<TextureBinding>,
}

/// Extension and optional parameters. Every field is written only when set,
/// keeping default-valued keys out of the emitted material file.
#[derive(Debug, Clone, Default)]
pub struct MaterialExt {
    pub double_sided: Option<bool>,
    pub uv_rotation: Option<f32>,
    pub emissive_strength: Option<f32>,
    pub ior: Option<f32>,
    pub specular: Option<f32>,
    pub specular_color: Option<[f32; 3]>,
    pub specular_texture: Option<usize>,
    pub specular_color_texture: Option<usize>,
    pub transmission: Option<f32>,
    pub transmission_texture: Option<usize>,
    pub thickness: Option<f32>,
    pub thickness_texture: Option<usize>,
    pub attenuation_color: Option<[f32; 3]>,
    pub attenuation_distance: Option<f32>,
    pub clearcoat: Option<f32>,
    pub clearcoat_roughness: Option<f32>,
    pub clearcoat_texture: Option<usize>,
    pub clearcoat_roughness_texture: Option<usize>,
    pub clearcoat_normal_texture: Option<usize>,
    pub sheen_color: Option<[f32; 3]>,
    pub sheen_roughness: Option<f32>,
    pub sheen_color_texture: Option<usize>,
    pub sheen_roughness_texture: Option<usize>,
    pub anisotropy_strength: Option<f32>,
    pub anisotropy_rotation: Option<f32>,
    pub anisotropy_texture: Option<usize>,
    pub samplers: MaterialSamplers,
}

/// Per-slot sampler overrides, keyed to the loader's sampler field names.
#[derive(Debug, Clone, Copy, Default)]
pub struct MaterialSamplers {
    pub base_color: Option<TextureSampler>,
    pub normal: Option<TextureSampler>,
    pub metallic_roughness: Option<TextureSampler>,
    pub occlusion: Option<TextureSampler>,
    pub emissive: Option<TextureSampler>,
    pub alpha: Option<TextureSampler>,
    pub clearcoat: Option<TextureSampler>,
    pub clearcoat_roughness: Option<TextureSampler>,
    pub clearcoat_normal: Option<TextureSampler>,
    pub sheen_color: Option<TextureSampler>,
    pub sheen_roughness: Option<TextureSampler>,
    pub specular: Option<TextureSampler>,
    pub transmission: Option<TextureSampler>,
    pub thickness: Option<TextureSampler>,
    pub anisotropy: Option<TextureSampler>,
}

/// Texture sampling settings. Mirrors the shape and serialized spelling of
/// `acacia_material::TextureSampler` without depending on that (wgpu-bearing)
/// crate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TextureSampler {
    pub wrap_u: SamplerWrap,
    pub wrap_v: SamplerWrap,
    pub mag: SamplerFilter,
    pub min: SamplerFilter,
    pub mip: SamplerFilter,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SamplerWrap {
    #[default]
    Repeat,
    Clamp,
    Mirror,
}

impl SamplerWrap {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            SamplerWrap::Repeat => "repeat",
            SamplerWrap::Clamp => "clamp",
            SamplerWrap::Mirror => "mirror",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SamplerFilter {
    #[default]
    Linear,
    Nearest,
}

impl SamplerFilter {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            SamplerFilter::Linear => "linear",
            SamplerFilter::Nearest => "nearest",
        }
    }
}

/// A texture the model references, either embedded or external.
#[derive(Debug, Clone)]
pub struct ModelTexture {
    pub source: TextureSource,
    /// Optional sampler hint the encoder may consult.
    pub sampler: Option<TextureSampler>,
    /// Color-space hint passed to the [`crate::texture::TextureEncoder`].
    pub color_space: ColorSpace,
}

#[derive(Debug, Clone)]
pub enum TextureSource {
    /// Raw texture bytes to encode and write as a sub-asset.
    Embedded {
        bytes: Vec<u8>,
        /// Original file name (with extension when known), used to choose the
        /// output extension.
        suggested_name: Option<String>,
    },
    /// A texture already present in the project.
    Asset { asset_id: AssetId },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ColorSpace {
    #[default]
    Srgb,
    Linear,
}

/// A shared skeleton. `rest_pose`, `parent_indices`, and
/// `inverse_bind_matrices` are all indexed by bone. `model_node_indices` keeps
/// the optional scene-node counterpart for each bone so imported animation can
/// drive ordinary node transforms as well as skinning.
#[derive(Debug, Clone, Default)]
pub struct ModelSkeleton {
    pub bone_names: Vec<String>,
    pub parent_indices: Vec<i16>,
    pub rest_pose: Vec<ModelBoneTransform>,
    pub inverse_bind_matrices: Vec<Mat4>,
    /// Index into [`ModelDocument::nodes`] for bones represented in the emitted
    /// node hierarchy. Synthetic controller-only bones use `None`.
    pub model_node_indices: Vec<Option<usize>>,
    /// Uniform conversion applied when a pose is copied back to the mapped
    /// node transform. glTF scene roots use the import scale; other nodes use
    /// `1.0`.
    pub model_node_import_scales: Vec<f32>,
}

#[derive(Debug, Clone, Copy)]
pub struct ModelBoneTransform {
    pub translation: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
}

impl Default for ModelBoneTransform {
    fn default() -> Self {
        Self {
            translation: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        }
    }
}

/// Per-vertex skin influences, one entry per mesh vertex, with unbounded
/// width. The emitter truncates to the top four weights and renormalizes.
///
/// `bind_correction` carries this mesh's own bind pose relative to the one
/// stored on the shared skeleton. A source file may bind each mesh at a
/// different pose (FBX writes one cluster per bone *and* mesh, glTF one
/// inverse-bind array per skin), while the skeleton can only hold a single
/// palette. Entry `j` is `skeleton_inverse_bind[j].inverse() * mesh_inverse_bind[j]`,
/// right-multiplied onto the shared skinning matrix at render time. Empty when
/// the mesh binds exactly like the skeleton, which is every single-skin model.
///
/// `node_bind_inverse` is the inverse of the skinned mesh node's own model-space
/// transform. The inverse bind matrices map geometry space into bone space, so
/// the palette already carries that node transform, and the renderer then
/// multiplies the skinned vertices by the entity's world matrix a second time.
/// Left-multiplying this inverse at render time cancels the first application
/// and leaves any genuine difference between the mesh's bind-time and current
/// node transforms intact.
#[derive(Debug, Clone)]
pub struct ModelSkin {
    pub influences: Vec<ModelInfluence>,
    pub bind_correction: Vec<Mat4>,
    pub node_bind_inverse: Mat4,
}

impl Default for ModelSkin {
    fn default() -> Self {
        // Hand-written because `Mat4::default()` is the *zero* matrix, which
        // would collapse every skinned mesh to a point.
        Self {
            influences: Vec::new(),
            bind_correction: Vec::new(),
            node_bind_inverse: Mat4::IDENTITY,
        }
    }
}

/// Largest per-element deviation from identity still treated as "binds like the
/// skeleton". Bind matrices are authored in centimeters and round-tripped
/// through f64, so exact equality is too strict.
const BIND_CORRECTION_EPSILON: f32 = 1e-6;

impl ModelSkin {
    /// Record this mesh's bind correction, dropping it when every entry is
    /// identity within [`BIND_CORRECTION_EPSILON`]. Single-skin models then emit
    /// exactly what they emitted before per-mesh bind poses were preserved.
    pub fn set_bind_correction(&mut self, correction: Vec<Mat4>) {
        let trivial = correction.iter().all(|m| {
            m.to_cols_array()
                .iter()
                .zip(Mat4::IDENTITY.to_cols_array().iter())
                .all(|(a, b)| (a - b).abs() <= BIND_CORRECTION_EPSILON)
        });
        self.bind_correction = if trivial { Vec::new() } else { correction };
    }
}

#[derive(Debug, Clone, Default)]
pub struct ModelInfluence {
    pub joints: Vec<u16>,
    pub weights: Vec<f32>,
}

/// One animation clip: per-node TRS tracks plus morph weight tracks.
#[derive(Debug, Clone, Default)]
pub struct ModelAnimation {
    pub name: String,
    pub duration: f32,
    pub sample_rate: f32,
    pub looping: bool,
    pub bone_tracks: Vec<ModelBoneTrack>,
    pub morph_tracks: Vec<ModelMorphTrack>,
}

#[derive(Debug, Clone)]
pub struct ModelBoneTrack {
    pub bone_index: u16,
    pub translations: Vec<ModelKeyframe<Vec3>>,
    pub rotations: Vec<ModelKeyframe<Quat>>,
    pub scales: Vec<ModelKeyframe<Vec3>>,
    pub interpolation: ModelInterpolation,
}

#[derive(Debug, Clone)]
pub struct ModelMorphTrack {
    pub target_name: String,
    pub target_bone_index: u16,
    pub weights: Vec<ModelKeyframe<f32>>,
    pub interpolation: ModelInterpolation,
}

#[derive(Debug, Clone, Copy)]
pub struct ModelKeyframe<T> {
    pub time: f32,
    pub value: T,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ModelInterpolation {
    Step,
    #[default]
    Linear,
    CubicSpline,
}

/// One morph target's per-vertex position and normal deltas.
#[derive(Debug, Clone, Default)]
pub struct ModelMorph {
    pub name: String,
    /// Weight authored on the source target before animation is applied.
    pub default_weight: f32,
    pub position_deltas: Vec<[f32; 3]>,
    pub normal_deltas: Vec<[f32; 3]>,
}

#[cfg(test)]
#[path = "tests/document/mod.rs"]
mod tests;
