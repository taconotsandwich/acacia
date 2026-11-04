use super::*;

pub(crate) const ANIMATION_GRAPH_MAGIC: &[u8; 4] = b"ACAG";
pub(crate) const ANIMATION_GRAPH_BINARY_VERSION: u16 = 3;

/// Encode the minimal runtime graph that plays a single clip for a skeleton.
///
/// FBX and other model importers use this as the automatic graph for imported
/// animated meshes. Author-authored graphs still use the full descriptor path.
pub fn encode_clip_graph_descriptor(skeleton_id: AssetId, clip_id: AssetId) -> Vec<u8> {
    encode_animation_graph_descriptor(&AnimationGraphDescriptor {
        source_nodes: Vec::new(),
        skeleton_id,
        parameters: Vec::new(),
        slots: Vec::new(),
        nodes: vec![AnimationNodeDescriptor::Clip {
            id: AnimationNodeId(1),
            clip: clip_id.into(),
            speed_parameter: None,
        }],
        output: AnimationNodeId(1),
    })
}

pub struct AnimationGraphLoader;

impl AssetLoader for AnimationGraphLoader {
    type Asset = AnimationGraph;

    fn load(&self, bytes: &[u8], ctx: &mut LoadContext) -> Result<AnimationGraph, AssetError> {
        let descriptor = decode_animation_graph_descriptor(bytes)
            .map_err(|err| AssetError::Deserialize(err.to_string()))?;
        // Import-side tools compile foot placement without `physics`; only a
        // runtime that would evaluate it needs the feature.
        if !cfg!(feature = "physics")
            && let Some(node) = descriptor
                .nodes
                .iter()
                .find(|node| matches!(node, AnimationNodeDescriptor::FootPlacement { .. }))
        {
            return Err(AssetError::Deserialize(format!(
                "{} node {} needs acacia-animation3d built with the `physics` feature",
                node.kind_name(),
                node.id().0
            )));
        }
        let graph = compile_descriptor(&descriptor)
            .map_err(|err| AssetError::Deserialize(err.to_string()))?;
        for dependency in referenced_assets(&descriptor) {
            ctx.add_dependency(dependency);
        }
        Ok(graph)
    }

    fn extensions(&self) -> &[&str] {
        &["acaciadata"]
    }
}

pub(crate) fn referenced_assets(descriptor: &AnimationGraphDescriptor) -> Vec<AssetId> {
    let mut assets = Vec::new();
    push_dependency(&mut assets, descriptor.skeleton_id);
    for node in &descriptor.nodes {
        match node {
            AnimationNodeDescriptor::Clip { clip, .. } => {
                for asset in clip.dependencies() {
                    push_dependency(&mut assets, asset);
                }
            }
            AnimationNodeDescriptor::BlendSpace1D { entries, .. } => {
                for entry in entries {
                    for asset in entry.clip.dependencies() {
                        push_dependency(&mut assets, asset);
                    }
                }
            }
            AnimationNodeDescriptor::BlendSpace2D { entries, .. } => {
                for entry in entries {
                    for asset in entry.clip.dependencies() {
                        push_dependency(&mut assets, asset);
                    }
                }
            }
            AnimationNodeDescriptor::Mirror { mirror_map_id, .. } => {
                push_dependency(&mut assets, *mirror_map_id);
            }
            AnimationNodeDescriptor::MotionMatch { database_id, .. } => {
                push_dependency(&mut assets, *database_id);
            }
            AnimationNodeDescriptor::Blend { .. }
            | AnimationNodeDescriptor::RestPose { .. }
            | AnimationNodeDescriptor::AdditiveBlend { .. }
            | AnimationNodeDescriptor::LayerBlend { .. }
            | AnimationNodeDescriptor::PlaybackChannel { .. }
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
