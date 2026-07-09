//! Shared model-import intermediate representation and emitter.
//!
//! Format frontends (FBX, glTF, ...) parse their source into a
//! [`ModelDocument`] and call [`emit_model`]. The emitter owns the single,
//! authoritative mapping from model data to Acacia assets: primary / sub-asset
//! assignment, byte-stable fragment strings, per-mesh LOD generation, skin
//! top-4 truncation, and node-file synthesis. Two frontends over one emitter
//! guarantee FBX and glTF produce identical asset structures.

mod document;
mod emit;
mod material;
mod node_build;
mod settings;
mod texture;

pub use document::{
    CameraProjection, ColorSpace, MaterialCore, MaterialExt, MaterialPipeline, MaterialSamplers,
    MaterialTextures, ModelAnimation, ModelBoneTrack, ModelBoneTransform, ModelCamera,
    ModelDocument, ModelInfluence, ModelInterpolation, ModelKeyframe, ModelLight, ModelMaterial,
    ModelMesh, ModelMorph, ModelMorphTrack, ModelNode, ModelSkeleton, ModelSkin, ModelTexture,
    ModelTransform, NodeAttachment, SamplerFilter, SamplerWrap, TextureBinding, TextureSampler,
    TextureSource,
};
pub use emit::emit_model;
pub use settings::{
    CubicSplineMode, LodSettings, MaterialSettingsFile, ModelImportSettings,
    TextureColorSpacePolicy,
};
pub use texture::{EncodedTexture, PassthroughEncoder, TextureEncodeRequest, TextureEncoder};
