use super::*;

pub(crate) const ANIMATION_GRAPH_MAGIC: &[u8; 4] = b"ACAG";
pub(crate) const ANIMATION_GRAPH_BINARY_V1: u16 = 1;

/// Encode the minimal runtime graph that plays a single clip for a skeleton.
///
/// FBX and other model importers use this as the automatic graph for imported
/// animated meshes. Author-authored graphs still use the full descriptor path.
pub fn encode_clip_graph_descriptor(skeleton_id: AssetId, clip_id: AssetId) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(54);
    bytes.extend_from_slice(ANIMATION_GRAPH_MAGIC);
    write_u16(&mut bytes, ANIMATION_GRAPH_BINARY_V1);
    write_u16(&mut bytes, 0);
    write_asset_id(&mut bytes, skeleton_id);

    write_u32(&mut bytes, 0);
    write_u32(&mut bytes, 0);

    write_u32(&mut bytes, 1);
    bytes.push(0);
    write_u32(&mut bytes, 1);
    write_asset_id(&mut bytes, clip_id);
    bytes.push(0);

    write_u32(&mut bytes, 1);
    bytes
}

fn write_u16(bytes: &mut Vec<u8>, value: u16) {
    bytes.extend_from_slice(&value.to_le_bytes());
}

fn write_u32(bytes: &mut Vec<u8>, value: u32) {
    bytes.extend_from_slice(&value.to_le_bytes());
}

fn write_asset_id(bytes: &mut Vec<u8>, asset: AssetId) {
    bytes.extend_from_slice(asset.uuid().as_bytes());
}

pub struct AnimationGraphLoader;

impl AssetLoader for AnimationGraphLoader {
    type Asset = CompiledAnimationGraph;

    fn load(
        &self,
        bytes: &[u8],
        ctx: &mut LoadContext,
    ) -> Result<CompiledAnimationGraph, AssetError> {
        let descriptor = decode_animation_graph_descriptor(bytes)
            .map_err(|err| AssetError::Deserialize(err.to_string()))?;
        for dependency in referenced_assets(&descriptor) {
            ctx.add_dependency(dependency);
        }
        compile_descriptor(&descriptor).map_err(|err| AssetError::Deserialize(err.to_string()))
    }

    fn extensions(&self) -> &[&str] {
        &["acag", "acanimgraph"]
    }
}

fn referenced_assets(descriptor: &AnimationGraphDescriptor) -> Vec<AssetId> {
    let mut assets = Vec::new();
    push_dependency(&mut assets, descriptor.skeleton_id);
    for node in &descriptor.nodes {
        match node {
            AnimationNodeDescriptor::Clip { clip_id, .. } => {
                push_dependency(&mut assets, *clip_id);
            }
            AnimationNodeDescriptor::BlendSpace1D { entries, .. } => {
                for entry in entries {
                    push_dependency(&mut assets, entry.clip_id);
                }
            }
            AnimationNodeDescriptor::BlendSpace2D { entries, .. } => {
                for entry in entries {
                    push_dependency(&mut assets, entry.clip_id);
                }
            }
            AnimationNodeDescriptor::Mirror { mirror_map_id, .. } => {
                push_dependency(&mut assets, *mirror_map_id);
            }
            AnimationNodeDescriptor::MotionMatch { database_id, .. } => {
                push_dependency(&mut assets, *database_id);
            }
            AnimationNodeDescriptor::Blend { .. }
            | AnimationNodeDescriptor::AdditiveBlend { .. }
            | AnimationNodeDescriptor::LayerBlend { .. }
            | AnimationNodeDescriptor::StateMachine { .. }
            | AnimationNodeDescriptor::Select { .. }
            | AnimationNodeDescriptor::Inertialize { .. }
            | AnimationNodeDescriptor::IKTwoBone { .. }
            | AnimationNodeDescriptor::IKChain { .. }
            | AnimationNodeDescriptor::LookAt { .. }
            | AnimationNodeDescriptor::FootPlacement { .. }
            | AnimationNodeDescriptor::FullBodyIK { .. }
            | AnimationNodeDescriptor::MontageSlot { .. } => {}
        }
    }
    assets
}

fn push_dependency(assets: &mut Vec<AssetId>, asset: AssetId) {
    if asset != AssetId::NIL && !assets.contains(&asset) {
        assets.push(asset);
    }
}
