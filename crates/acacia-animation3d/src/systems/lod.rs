use crate::skeleton::{BoneLodError, SkeletonLod};

impl AnimationEntityEvaluationScratch {
    fn prepare_lod(
        &mut self,
        skeleton: &Skeleton,
        graph: &AnimationGraph,
        animator: &mut Animator3D,
    ) -> Result<Option<Arc<SkeletonLod>>, BoneLodError> {
        let key = (
            std::ptr::from_ref(skeleton).addr(),
            std::ptr::from_ref(graph).addr(),
            animator.lod_level,
        );
        if self.lod_binding_key != Some(key) {
            self.lod =
                if animator.lod_level == 0 || skeleton.bone_lods.is_empty() {
                    None
                } else {
                    let level = (animator.lod_level as usize - 1).min(skeleton.bone_lods.len() - 1);
                    let mut required = skeleton.bone_lods[level].required_bones.clone();
                    // The current motion database schema identifies its six feature
                    // bones by their full indices. LOD must not change that meaning.
                    if graph.nodes.iter().any(|node| {
                        matches!(node, crate::graph::node::GraphNode::MotionMatch { .. })
                    }) {
                        required.extend(0..skeleton.bone_count.min(6));
                    }
                    Some(Arc::new(SkeletonLod::compile(skeleton, required)?))
                };
            let bones = self
                .lod
                .as_ref()
                .map(|lod| lod.bones().to_vec())
                .unwrap_or_else(|| (0..skeleton.bone_count).collect());
            animator
                .graph_instance
                .runtime
                .set_pose_layout(&bones, skeleton);
            self.lod_binding_key = Some(key);
        }
        Ok(self.lod.clone())
    }
}
