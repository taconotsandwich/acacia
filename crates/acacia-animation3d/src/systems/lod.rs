use crate::skeleton::{BoneLodError, SkeletonLod};

type AnimationBindingKey = (usize, usize, u8);
type SharedAnimationBinding = Arc<Result<AnimationPoseBinding, BoneLodError>>;

struct AnimationPoseBinding {
    lod: Option<Arc<SkeletonLod>>,
    bones: Vec<u16>,
    continuous: bool,
}

impl AnimationPoseBinding {
    fn compile(
        skeleton: &Skeleton,
        graph: &AnimationGraph,
        lod_level: u8,
    ) -> Result<Self, BoneLodError> {
        let lod = if lod_level == 0 || skeleton.bone_lods.is_empty() {
            skeleton.validate()?;
            None
        } else {
            let level = (lod_level as usize - 1).min(skeleton.bone_lods.len() - 1);
            let mut required = skeleton.bone_lods[level].required_bones.clone();
            // Motion database features address the first six original bones.
            if graph
                .nodes
                .iter()
                .any(|node| matches!(node, crate::graph::node::GraphNode::MotionMatch { .. }))
            {
                required.extend(0..skeleton.bone_count.min(6));
            }
            Some(Arc::new(SkeletonLod::compile(skeleton, required)?))
        };
        let bones = lod.as_ref().map_or_else(
            || (0..skeleton.bone_count).collect(),
            |lod| lod.bones().to_vec(),
        );
        Ok(Self {
            lod,
            bones,
            continuous: graph_requires_continuous_evaluation(graph),
        })
    }
}

fn animation_binding_key(
    skeleton: &Skeleton,
    graph: &AnimationGraph,
    lod: u8,
) -> AnimationBindingKey {
    (
        std::ptr::from_ref(skeleton).addr(),
        std::ptr::from_ref(graph).addr(),
        lod,
    )
}

struct AnimationBindingEntry {
    // Keep both immutable assets alive: pointer identities cannot be reused
    // while a compatible group still retains its binding after a reload.
    _skeleton: Arc<Skeleton>,
    _graph: Arc<AnimationGraph>,
    binding: SharedAnimationBinding,
}

#[derive(Default)]
struct AnimationBindingCache {
    entries: HashMap<AnimationBindingKey, AnimationBindingEntry>,
}

impl AnimationBindingCache {
    fn bind(
        &mut self,
        skeleton: &Arc<Skeleton>,
        graph: &Arc<AnimationGraph>,
        animator: &mut Animator3D,
        scratch: &mut AnimationEntityEvaluationScratch,
    ) {
        if scratch.lod_binding_key
            != Some(animation_binding_key(skeleton, graph, animator.lod_level))
        {
            let binding = self.resolve(skeleton, graph, animator.lod_level);
            scratch.bind_pose_layout(skeleton, graph, animator, binding);
        }
    }

    fn resolve(
        &mut self,
        skeleton: &Arc<Skeleton>,
        graph: &Arc<AnimationGraph>,
        lod: u8,
    ) -> SharedAnimationBinding {
        let key = animation_binding_key(skeleton, graph, lod);
        self.entries
            .entry(key)
            .or_insert_with(|| AnimationBindingEntry {
                _skeleton: skeleton.clone(),
                _graph: graph.clone(),
                binding: Arc::new(AnimationPoseBinding::compile(skeleton, graph, lod)),
            })
            .binding
            .clone()
    }

    fn release_unused(&mut self) {
        self.entries
            .retain(|_, entry| Arc::strong_count(&entry.binding) > 1);
    }
}

impl AnimationEntityEvaluationScratch {
    fn bind_pose_layout(
        &mut self,
        skeleton: &Skeleton,
        graph: &AnimationGraph,
        animator: &mut Animator3D,
        binding: SharedAnimationBinding,
    ) {
        let key = animation_binding_key(skeleton, graph, animator.lod_level);
        if self.lod_binding_key == Some(key) {
            return;
        }
        if let Ok(binding) = binding.as_ref() {
            animator
                .graph_instance
                .runtime
                .set_pose_layout(&binding.bones, skeleton);
        }
        self.binding = Some(binding);
        self.lod_binding_key = Some(key);
    }

    fn prepare_lod(
        &mut self,
        skeleton: &Skeleton,
        graph: &AnimationGraph,
        animator: &mut Animator3D,
    ) -> Result<Option<Arc<SkeletonLod>>, BoneLodError> {
        let key = animation_binding_key(skeleton, graph, animator.lod_level);
        if self.lod_binding_key != Some(key) {
            let binding = Arc::new(AnimationPoseBinding::compile(
                skeleton,
                graph,
                animator.lod_level,
            ));
            self.bind_pose_layout(skeleton, graph, animator, binding);
        }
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
