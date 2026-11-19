//! The bones a bone LOD level keeps for what reads or writes them: the graph's
//! nodes, the assets they reference and the entity's own consumers.

use std::sync::Arc;

use acacia_core::AssetId;
use acacia_loader::AssetServer;

use crate::graph::node::{AnimationGraph, GraphNode, MirrorMapping};
use crate::motion_matching::database::MotionDatabase;
use crate::retarget::RetargetMap;
use crate::skeleton::Skeleton;

/// A graph's reference to an asset whose content adds bones to a LOD level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LodDependency {
    MotionDatabase(AssetId),
    MirrorMapping(AssetId),
    RetargetMap(AssetId),
}

/// A loaded [`LodDependency`].
#[derive(Debug, Clone)]
pub enum LodAsset {
    MotionDatabase(Arc<MotionDatabase>),
    MirrorMapping(Arc<MirrorMapping>),
    RetargetMap(Arc<RetargetMap>),
}

impl LodDependency {
    /// The asset `server` holds loaded. Never starts a load: evaluation
    /// requests missing assets itself.
    pub fn resolve(self, server: &AssetServer) -> Option<LodAsset> {
        match self {
            Self::MotionDatabase(id) => server
                .get_handle::<MotionDatabase>(id)?
                .get()
                .map(LodAsset::MotionDatabase),
            Self::MirrorMapping(id) => server
                .get_handle::<MirrorMapping>(id)?
                .get()
                .map(LodAsset::MirrorMapping),
            Self::RetargetMap(id) => server
                .get_handle::<RetargetMap>(id)?
                .get()
                .map(LodAsset::RetargetMap),
        }
    }

    fn id(self) -> AssetId {
        let (Self::MotionDatabase(id) | Self::MirrorMapping(id) | Self::RetargetMap(id)) = self;
        id
    }
}

impl LodAsset {
    /// The loaded value's address; a reload is a new identity.
    pub(crate) fn identity(&self) -> usize {
        match self {
            Self::MotionDatabase(asset) => Arc::as_ptr(asset).addr(),
            Self::MirrorMapping(asset) => Arc::as_ptr(asset).addr(),
            Self::RetargetMap(asset) => Arc::as_ptr(asset).addr(),
        }
    }
}

/// The assets whose content [`derive_lod_bones`] reads for `graph`, each once,
/// in node order.
pub fn lod_dependencies(graph: &AnimationGraph) -> Vec<LodDependency> {
    let mut dependencies = Vec::new();
    let mut add = |dependency: LodDependency| {
        if dependency.id() != AssetId::NIL && !dependencies.contains(&dependency) {
            dependencies.push(dependency);
        }
    };
    for node in &graph.nodes {
        match node {
            GraphNode::MotionMatch { db_id, .. } => add(LodDependency::MotionDatabase(*db_id)),
            GraphNode::Mirror { mirror_map_id, .. } => {
                add(LodDependency::MirrorMapping(*mirror_map_id));
            }
            GraphNode::SampleClip { clip, .. } => {
                if let Some(map) = clip.retarget_map {
                    add(LodDependency::RetargetMap(map));
                }
            }
            GraphNode::BlendSpace1D { entries, .. } => entries
                .iter()
                .filter_map(|entry| entry.clip.retarget_map)
                .for_each(|map| add(LodDependency::RetargetMap(map))),
            GraphNode::BlendSpace2D { entries, .. } => entries
                .iter()
                .filter_map(|entry| entry.clip.retarget_map)
                .for_each(|map| add(LodDependency::RetargetMap(map))),
            _ => {}
        }
    }
    dependencies
}

/// The original bones of `skeleton`, the skeleton asset `skeleton_id`, that
/// LOD `lod_level` evaluates for `graph`, sorted: the level's authored bones
/// and every bone a constraint node solves, a loaded asset in `assets` reads
/// or `entity_bones` names, each with its ancestors. Level 0, or a skeleton
/// without levels, keeps every bone.
///
/// `assets` are loaded [`lod_dependencies`] of `graph`; one the animator would
/// not bind adds nothing. Bones outside the skeleton are ignored.
pub fn derive_lod_bones(
    skeleton_id: AssetId,
    skeleton: &Skeleton,
    graph: &AnimationGraph,
    lod_level: u8,
    assets: &[LodAsset],
    entity_bones: &[u16],
) -> Vec<u16> {
    if lod_level == 0 || skeleton.bone_lods.is_empty() {
        return (0..skeleton.bone_count).collect();
    }
    let level = (lod_level as usize - 1).min(skeleton.bone_lods.len() - 1);
    let mut kept = Kept::new(skeleton);
    kept.keep_all(&skeleton.bone_lods[level].required_bones);
    kept.keep_all(entity_bones);
    for node in &graph.nodes {
        kept.keep_node(node);
    }
    for asset in assets {
        match asset {
            LodAsset::MotionDatabase(database) if database.schema.matches(skeleton) => {
                kept.keep_all(&database.schema.pose_bones);
            }
            LodAsset::RetargetMap(map) if map.targets(skeleton_id, skeleton) => {
                for goal in map.goals() {
                    kept.keep_all(&goal.chain);
                }
            }
            _ => {}
        }
    }
    // Mirroring swaps each pair only when both sides are evaluated, and a
    // twin's ancestors can hold further pairs.
    let mut changed = true;
    while changed {
        changed = false;
        for asset in assets {
            let LodAsset::MirrorMapping(mapping) = asset else {
                continue;
            };
            for &(left, right) in &mapping.bone_pairs {
                if kept.contains(left) {
                    changed |= kept.keep(right);
                }
                if kept.contains(right) {
                    changed |= kept.keep(left);
                }
            }
        }
    }
    kept.bones()
}

/// A parent-closed set of original bones.
struct Kept<'a> {
    parents: &'a [i16],
    kept: Vec<bool>,
}

impl<'a> Kept<'a> {
    fn new(skeleton: &'a Skeleton) -> Self {
        Self {
            parents: &skeleton.parent_indices,
            kept: vec![false; skeleton.bone_count as usize],
        }
    }

    fn contains(&self, bone: u16) -> bool {
        self.kept.get(bone as usize).copied().unwrap_or(false)
    }

    /// Keep `bone` and its ancestors, and report whether that added any.
    fn keep(&mut self, bone: u16) -> bool {
        let mut added = false;
        let mut bone = bone as usize;
        while let Some(kept) = self.kept.get_mut(bone) {
            // A kept bone's ancestors are kept. This also ends a walk around a
            // parent cycle, which the LOD compile then rejects.
            if *kept {
                break;
            }
            *kept = true;
            added = true;
            let Some(Ok(parent)) = self
                .parents
                .get(bone)
                .map(|&parent| usize::try_from(parent))
            else {
                break;
            };
            bone = parent;
        }
        added
    }

    fn keep_all(&mut self, bones: &[u16]) {
        for &bone in bones {
            self.keep(bone);
        }
    }

    fn keep_node(&mut self, node: &GraphNode) {
        match node {
            GraphNode::IKTwoBone { config, .. } => {
                self.keep_all(&[config.root_bone, config.mid_bone, config.tip_bone]);
            }
            GraphNode::IKChain { config, .. } => self.keep_all(&config.bone_chain),
            GraphNode::LookAt { config, .. } => self.keep_all(&config.bone_chain),
            GraphNode::FootPlacement { config, .. } => {
                self.keep_all(&[
                    config.left_foot_bone,
                    config.right_foot_bone,
                    config.hip_bone,
                ]);
                self.keep_all(&config.left_ik_chain);
                self.keep_all(&config.right_ik_chain);
            }
            GraphNode::FullBodyIK { config, .. } => {
                for effector in &config.effectors {
                    self.keep(effector.bone_index);
                }
            }
            _ => {}
        }
    }

    fn bones(&self) -> Vec<u16> {
        (0..=u16::MAX)
            .zip(&self.kept)
            .filter_map(|(bone, &kept)| kept.then_some(bone))
            .collect()
    }
}
