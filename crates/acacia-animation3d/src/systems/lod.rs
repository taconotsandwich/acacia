use std::collections::HashMap;
use std::ops::DerefMut;
use std::sync::Arc;

use acacia_core::{AssetId, Entity};
use acacia_loader::AssetServer;

use crate::components::{Animator3D, SocketAttachment3D};
use crate::graph::lod::{LodAsset, LodDependency, derive_lod_bones, lod_dependencies};
use crate::graph::node::AnimationGraph3D;
use crate::skeleton::{BoneLodError, Skeleton3D, SkeletonLod};

use super::evaluation_cache::{AnimationEntityEvaluationScratch, graph_requires_continuous_evaluation};

pub(super) type SharedAnimationBinding = Arc<Result<AnimationPoseBinding, BoneLodError>>;

/// Everything a pose binding derives from, with assets identified by address.
#[derive(Clone, Default, PartialEq, Eq, Hash)]
pub(super) struct AnimationBindingKey {
    skeleton: usize,
    graph: usize,
    lod: u8,
    /// Per graph LOD dependency, in [`lod_dependencies`] order: the loaded
    /// asset's identity, or 0 while it is not loaded.
    dependencies: Vec<usize>,
    /// Sorted, distinct bones the entity's own consumers read.
    entity_bones: Vec<u16>,
}

/// Where a shared binding finds its graph's assets and its entity's bones.
#[derive(Clone, Copy)]
pub(super) struct AnimationBindingSource<'a> {
    pub(super) server: Option<&'a AssetServer>,
    /// The entity's skeleton asset, which bound retarget maps target.
    pub(super) skeleton_id: AssetId,
    pub(super) entity: Option<Entity>,
    pub(super) ragdoll: Option<&'a crate::ragdoll::RagdollMapping3D>,
}

pub(super) struct AnimationPoseBinding {
    pub(super) lod: Option<Arc<SkeletonLod>>,
    pub(super) bones: Vec<u16>,
    pub(super) continuous: bool,
}

/// Whether bone LOD `lod` evaluates a subset of `skeleton`.
fn uses_bone_lod(skeleton: &Skeleton3D, lod: u8) -> bool {
    lod != 0 && !skeleton.bone_lods.is_empty()
}

impl AnimationPoseBinding {
    pub(super) fn compile(
        skeleton_id: AssetId,
        skeleton: &Skeleton3D,
        graph: &AnimationGraph3D,
        lod_level: u8,
        assets: &[LodAsset],
        entity_bones: &[u16],
    ) -> Result<Self, BoneLodError> {
        let lod = if uses_bone_lod(skeleton, lod_level) {
            let level = (lod_level as usize - 1).min(skeleton.bone_lods.len() - 1);
            let derived = derive_lod_bones(skeleton_id, skeleton, graph, lod_level, assets, entity_bones);
            // An authored bone outside the skeleton fails its level; the
            // derivation ignores such bones.
            let authored = skeleton.bone_lods[level].required_bones.iter().copied();
            Some(Arc::new(SkeletonLod::compile(skeleton, authored.chain(derived))?))
        } else {
            skeleton.validate()?;
            None
        };
        let bones = lod
            .as_ref()
            .map_or_else(|| (0..skeleton.bone_count).collect(), |lod| lod.bones().to_vec());
        Ok(Self {
            lod,
            bones,
            continuous: graph_requires_continuous_evaluation(graph),
        })
    }
}

/// Look up each of `dependencies` in `server` into `identities`, and the
/// loaded ones into `assets`.
fn resolve_lod_assets(
    dependencies: &[LodDependency],
    server: Option<&AssetServer>,
    identities: &mut Vec<usize>,
    assets: &mut Vec<LodAsset>,
) {
    identities.clear();
    assets.clear();
    for dependency in dependencies {
        let asset = server.and_then(|server| dependency.resolve(server));
        identities.push(asset.as_ref().map_or(0, LodAsset::identity));
        assets.extend(asset);
    }
}

/// A graph's LOD dependencies and those loaded at its latest lookup.
pub(super) struct GraphLodAssets {
    // The graph's address keys this record.
    _graph: Arc<AnimationGraph3D>,
    dependencies: Vec<LodDependency>,
    identities: Vec<usize>,
    assets: Vec<LodAsset>,
    pass: Option<u64>,
}

pub(super) struct AnimationBindingEntry {
    // Keep every asset the key names alive: their addresses cannot be reused
    // while a compatible group still retains this binding after a reload.
    _skeleton: Arc<Skeleton3D>,
    _graph: Arc<AnimationGraph3D>,
    _assets: Vec<LodAsset>,
    binding: SharedAnimationBinding,
}

#[derive(Default)]
pub(super) struct AnimationBindingCache {
    pub(super) entries: HashMap<AnimationBindingKey, AnimationBindingEntry>,
    /// By graph address.
    pub(super) graphs: HashMap<usize, GraphLodAssets>,
    /// The skeleton entity and bone of every socket attachment, sorted.
    sockets: Vec<(Entity, u16)>,
    /// The latest key looked up; its buffers are reused.
    key: AnimationBindingKey,
    pass: u64,
}

impl AnimationBindingCache {
    /// Start an evaluation pass over the current `sockets`. Each graph's
    /// dependencies are looked up again on its first bind in the pass.
    pub(super) fn begin_pass<'a>(&mut self, sockets: impl IntoIterator<Item = &'a SocketAttachment3D>) {
        self.pass = self.pass.wrapping_add(1);
        self.sockets.clear();
        self.sockets.extend(
            sockets
                .into_iter()
                .map(|socket| (socket.skeleton_entity, socket.bone_index)),
        );
        self.sockets.sort_unstable();
    }

    pub(super) fn bind(
        &mut self,
        source: AnimationBindingSource<'_>,
        skeleton: &Arc<Skeleton3D>,
        graph: &Arc<AnimationGraph3D>,
        animator: &mut impl DerefMut<Target = Animator3D>,
        scratch: &mut AnimationEntityEvaluationScratch,
    ) {
        self.fill_key(source, skeleton, graph, animator.lod_level);
        if scratch.lod_binding_key.as_ref() != Some(&self.key) {
            let binding = self.resolve(source, skeleton, graph, animator.lod_level);
            scratch.bind_pose_layout(self.key.clone(), skeleton, animator, binding);
        }
    }

    pub(super) fn resolve(
        &mut self,
        source: AnimationBindingSource<'_>,
        skeleton: &Arc<Skeleton3D>,
        graph: &Arc<AnimationGraph3D>,
        lod: u8,
    ) -> SharedAnimationBinding {
        self.fill_key(source, skeleton, graph, lod);
        if let Some(entry) = self.entries.get(&self.key) {
            return entry.binding.clone();
        }
        let assets = self
            .graphs
            .get(&self.key.graph)
            .map_or(&[][..], |record| &record.assets);
        let binding = Arc::new(AnimationPoseBinding::compile(
            source.skeleton_id,
            skeleton,
            graph,
            lod,
            assets,
            &self.key.entity_bones,
        ));
        self.entries.insert(
            self.key.clone(),
            AnimationBindingEntry {
                _skeleton: skeleton.clone(),
                _graph: graph.clone(),
                _assets: assets.to_vec(),
                binding: binding.clone(),
            },
        );
        binding
    }

    fn fill_key(
        &mut self,
        source: AnimationBindingSource<'_>,
        skeleton: &Arc<Skeleton3D>,
        graph: &Arc<AnimationGraph3D>,
        lod: u8,
    ) {
        let key = &mut self.key;
        key.skeleton = Arc::as_ptr(skeleton).addr();
        key.graph = Arc::as_ptr(graph).addr();
        key.lod = lod;
        key.dependencies.clear();
        key.entity_bones.clear();
        if !uses_bone_lod(skeleton, lod) {
            return;
        }
        let record = self.graphs.entry(key.graph).or_insert_with(|| GraphLodAssets {
            _graph: graph.clone(),
            dependencies: lod_dependencies(graph),
            identities: Vec::new(),
            assets: Vec::new(),
            pass: None,
        });
        if record.pass != Some(self.pass) {
            record.pass = Some(self.pass);
            resolve_lod_assets(
                &record.dependencies,
                source.server,
                &mut record.identities,
                &mut record.assets,
            );
        }
        key.dependencies.extend_from_slice(&record.identities);
        if let Some(entity) = source.entity {
            let first = self.sockets.partition_point(|&(owner, _)| owner < entity);
            key.entity_bones.extend(
                self.sockets[first..]
                    .iter()
                    .take_while(|&&(owner, _)| owner == entity)
                    .map(|&(_, bone)| bone),
            );
        }
        if let Some(ragdoll) = source.ragdoll {
            key.entity_bones
                .extend(ragdoll.bones().iter().map(|bone| bone.bone_index));
        }
        key.entity_bones.retain(|&bone| bone < skeleton.bone_count);
        key.entity_bones.sort_unstable();
        key.entity_bones.dedup();
    }

    pub(super) fn release_unused(&mut self) {
        self.entries.retain(|_, entry| Arc::strong_count(&entry.binding) > 1);
        let entries = &self.entries;
        self.graphs
            .retain(|graph, _| entries.keys().any(|key| key.graph == *graph));
    }
}

impl AnimationEntityEvaluationScratch {
    fn bind_pose_layout(
        &mut self,
        key: AnimationBindingKey,
        skeleton: &Skeleton3D,
        animator: &mut Animator3D,
        binding: SharedAnimationBinding,
    ) {
        if let Ok(binding) = binding.as_ref() {
            animator
                .graph_instance
                .runtime
                .set_pose_layout(&binding.bones, skeleton);
        }
        self.binding = Some(binding);
        self.lod_binding_key = Some(key);
        // A loaded asset or a socket can change the layout while every input
        // `needs_evaluation` compares stays the same.
        self.settled = false;
    }

    /// Bind the layout derived from `graph` and the assets `server` holds, for
    /// no entity bones, unless a binding for this skeleton, graph and level is
    /// installed, as [`AnimationBindingCache::bind`] installs one first.
    pub(super) fn bind_unshared(
        &mut self,
        server: Option<&AssetServer>,
        skeleton_id: AssetId,
        skeleton: &Skeleton3D,
        graph: &AnimationGraph3D,
        animator: &mut Animator3D,
    ) {
        let mut key = AnimationBindingKey {
            skeleton: std::ptr::from_ref(skeleton).addr(),
            graph: std::ptr::from_ref(graph).addr(),
            lod: animator.lod_level,
            ..AnimationBindingKey::default()
        };
        if self.lod_binding_key.as_ref().is_some_and(|installed| {
            (installed.skeleton, installed.graph, installed.lod) == (key.skeleton, key.graph, key.lod)
        }) {
            return;
        }
        let mut assets = Vec::new();
        if uses_bone_lod(skeleton, key.lod) {
            resolve_lod_assets(&lod_dependencies(graph), server, &mut key.dependencies, &mut assets);
        }
        let binding = AnimationPoseBinding::compile(skeleton_id, skeleton, graph, key.lod, &assets, &[]);
        self.bind_pose_layout(key, skeleton, animator, Arc::new(binding));
    }

    pub(super) fn prepare_lod(
        &mut self,
        skeleton: &Skeleton3D,
        graph: &AnimationGraph3D,
        animator: &mut Animator3D,
    ) -> Result<Option<Arc<SkeletonLod>>, BoneLodError> {
        self.bind_unshared(None, graph.skeleton_id, skeleton, graph, animator);
        let binding = self
            .binding
            .as_ref()
            .expect("prepared pose binding")
            .as_ref()
            .as_ref()
            .map_err(Clone::clone)?;
        // Reset/rollback can clear graph history without replacing its assets.
        if animator.graph_instance.runtime.pose_bones.is_none() {
            animator
                .graph_instance
                .runtime
                .set_pose_layout(&binding.bones, skeleton);
        }
        Ok(binding.lod.clone())
    }
}
