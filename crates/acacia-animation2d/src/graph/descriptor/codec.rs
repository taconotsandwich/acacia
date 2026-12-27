//! Binary `AG2D` descriptor codec and [`acacia_loader::AssetLoader`] for
//! [`AnimationGraph2D`].

use acacia_binary::typed_payload;
use acacia_core::{Asset, AssetId};
use acacia_loader::{AssetError, AssetLoader, LoadContext};

use crate::graph::node::AnimationGraph2D;

use super::compile::compile_descriptor_2d;
use super::{AnimationGraph2DDescriptor, AnimationNode2DDescriptor};

/// 4-byte binary magic prefix for compiled 2D animation graph descriptors.
pub const ANIMATION_GRAPH_2D_MAGIC: &[u8; 4] = b"AG2D";
/// Binary format version (`0`).
pub const ANIMATION_GRAPH_2D_BINARY_VERSION: u16 = 0;

const HEADER_BYTES: usize = 8;

/// Encodes `descriptor` with the `AG2D` header (`version = 0`, `reserved = 0`).
pub fn encode_animation_graph_2d_descriptor(descriptor: &AnimationGraph2DDescriptor) -> Vec<u8> {
    let payload = typed_payload::encode(AnimationGraph2D::TYPE_NAME, descriptor)
        .expect("AnimationGraph2DDescriptor serializes cleanly");
    let mut bytes = Vec::with_capacity(HEADER_BYTES + payload.len());
    bytes.extend_from_slice(ANIMATION_GRAPH_2D_MAGIC);
    bytes.extend_from_slice(&ANIMATION_GRAPH_2D_BINARY_VERSION.to_le_bytes());
    bytes.extend_from_slice(&0u16.to_le_bytes());
    bytes.extend_from_slice(&payload);
    bytes
}

/// Decodes an `AG2D` binary descriptor, rejecting wrong magic, version, or reserved bytes.
pub fn decode_animation_graph_2d_descriptor(bytes: &[u8]) -> Result<AnimationGraph2DDescriptor, AssetError> {
    if bytes.len() < HEADER_BYTES {
        return Err(AssetError::Deserialize(
            "2D animation graph payload is truncated".into(),
        ));
    }
    if &bytes[0..4] != ANIMATION_GRAPH_2D_MAGIC {
        return Err(AssetError::Deserialize(
            "invalid 2D animation graph magic (expected AG2D)".into(),
        ));
    }
    let version = u16::from_le_bytes([bytes[4], bytes[5]]);
    if version != ANIMATION_GRAPH_2D_BINARY_VERSION {
        return Err(AssetError::Deserialize(format!(
            "unsupported 2D animation graph version {version}; expected {ANIMATION_GRAPH_2D_BINARY_VERSION}"
        )));
    }
    let reserved = u16::from_le_bytes([bytes[6], bytes[7]]);
    if reserved != 0 {
        return Err(AssetError::Deserialize(format!(
            "non-zero reserved field {reserved} in 2D animation graph header"
        )));
    }
    typed_payload::decode(AnimationGraph2D::TYPE_NAME, &bytes[HEADER_BYTES..])
        .map_err(|err| AssetError::Deserialize(err.to_string()))
}

/// Collects every unique non-nil asset referenced by `descriptor`.
pub fn referenced_assets_2d(descriptor: &AnimationGraph2DDescriptor) -> Vec<AssetId> {
    let mut assets = Vec::new();
    push_dep(&mut assets, descriptor.skeleton_id);
    for node in &descriptor.nodes {
        match node {
            AnimationNode2DDescriptor::Clip { clip_id, .. } => push_dep(&mut assets, *clip_id),
            AnimationNode2DDescriptor::BlendSpace1D { entries, .. } => {
                for entry in entries {
                    push_dep(&mut assets, entry.clip_id);
                }
            }
            AnimationNode2DDescriptor::BlendSpace2D { entries, .. } => {
                for entry in entries {
                    push_dep(&mut assets, entry.clip_id);
                }
            }
            AnimationNode2DDescriptor::RestPose { .. }
            | AnimationNode2DDescriptor::Blend2 { .. }
            | AnimationNode2DDescriptor::Additive { .. }
            | AnimationNode2DDescriptor::PlaybackChannel { .. }
            | AnimationNode2DDescriptor::MontageSlot { .. } => {}
        }
    }
    assets
}

fn push_dep(assets: &mut Vec<AssetId>, id: AssetId) {
    if id != AssetId::NIL && !assets.contains(&id) {
        assets.push(id);
    }
}

/// `.acaciadata` asset loader for [`AnimationGraph2D`].
pub struct AnimationGraph2DLoader;

impl AssetLoader for AnimationGraph2DLoader {
    type Asset = AnimationGraph2D;

    fn load(&self, bytes: &[u8], ctx: &mut LoadContext) -> Result<AnimationGraph2D, AssetError> {
        let descriptor = decode_animation_graph_2d_descriptor(bytes)?;
        let graph = compile_descriptor_2d(&descriptor).map_err(|err| AssetError::Deserialize(err.to_string()))?;
        for dependency in referenced_assets_2d(&descriptor) {
            ctx.add_dependency(dependency);
        }
        Ok(graph)
    }

    fn extensions(&self) -> &[&str] {
        &["acaciadata"]
    }
}
