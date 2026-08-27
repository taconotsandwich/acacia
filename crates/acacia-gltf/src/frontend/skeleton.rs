impl<'a> Builder<'a> {
    fn build_skeleton(&mut self) {
        if !(self.settings.import_skinning || self.settings.import_animations) {
            return;
        }
        let document = self.document;
        let buffers = self.buffers;
        let skins: Vec<gltf::Skin<'a>> = document.skins().collect();
        let animated_nodes = self.animation_target_nodes();

        // Collect every joint node across all skins with its inverse-bind
        // matrix (first skin that references a joint wins). Skins may bind the
        // same joint differently, so this palette is only the reference frame:
        // each skin's own bind pose is preserved as a
        // `ModelSkin::bind_correction` relative to it (see
        // `Builder::bind_correction`).
        let mut joint_set: HashSet<usize> = HashSet::new();
        let mut ibm_by_node: HashMap<usize, Mat4> = HashMap::new();
        for skin in &skins {
            let joints: Vec<usize> = skin.joints().map(|node| node.index()).collect();
            let reader = skin.reader(|b| buffers.get(b.index()).map(|d| d.0.as_slice()));
            let ibms: Vec<Mat4> = reader
                .read_inverse_bind_matrices()
                .map(|iter| iter.map(|m| Mat4::from_cols_array_2d(&m)).collect())
                .unwrap_or_default();
            for (i, &joint) in joints.iter().enumerate() {
                joint_set.insert(joint);
                let ibm = ibms.get(i).copied().unwrap_or(Mat4::IDENTITY);
                ibm_by_node.entry(joint).or_insert(ibm);
            }
        }
        let mut skeleton_nodes: HashSet<usize> = joint_set
            .iter()
            .copied()
            .chain(animated_nodes.iter().copied())
            .collect();
        let seeds: Vec<usize> = skeleton_nodes.iter().copied().collect();
        for seed in seeds {
            let mut current = self.node_parent.get(&seed).copied();
            while let Some(parent) = current {
                skeleton_nodes.insert(parent);
                current = self.node_parent.get(&parent).copied();
            }
        }
        if skeleton_nodes.is_empty() {
            return;
        }

        // Assign bone indices in scene DFS order so parents precede children,
        // then append any skeleton nodes that are not reachable from a scene.
        let mut skeleton = ModelSkeleton::default();
        let order = self.scene_order.clone();
        for node_idx in order {
            if skeleton_nodes.contains(&node_idx) {
                self.push_bone(node_idx, &mut skeleton, &ibm_by_node);
            }
        }
        let mut remaining: Vec<usize> = skeleton_nodes.into_iter().collect();
        remaining.sort_by_key(|node_idx| (self.node_depth(*node_idx), *node_idx));
        for node_idx in remaining {
            self.push_bone(node_idx, &mut skeleton, &ibm_by_node);
        }
        self.doc.skeleton = Some(skeleton);
    }

    fn push_bone(
        &mut self,
        node_idx: usize,
        skeleton: &mut ModelSkeleton,
        ibm_by_node: &HashMap<usize, Mat4>,
    ) {
        if self.bone_index.contains_key(&node_idx) {
            return;
        }
        let document = self.document;
        let Some(node) = document.nodes().nth(node_idx) else {
            return;
        };
        let bone_idx = skeleton.bone_names.len() as u16;
        self.bone_index.insert(node_idx, bone_idx);
        skeleton.bone_names.push(bone_name(&node));
        skeleton
            .parent_indices
            .push(self.nearest_bone_parent(node_idx));
        skeleton.rest_pose.push(bone_transform_of(&node));
        skeleton.inverse_bind_matrices.push(
            ibm_by_node
                .get(&node_idx)
                .copied()
                .unwrap_or(Mat4::IDENTITY),
        );
        skeleton.model_node_indices.push(None);
        skeleton
            .model_node_import_scales
            .push(if self.node_parent.contains_key(&node_idx) {
                1.0
            } else {
                self.settings.scale
            });
    }

    fn nearest_bone_parent(&self, node_idx: usize) -> i16 {
        let mut current = self.node_parent.get(&node_idx).copied();
        while let Some(parent) = current {
            if let Some(&bone) = self.bone_index.get(&parent) {
                return bone as i16;
            }
            current = self.node_parent.get(&parent).copied();
        }
        -1
    }

    fn node_depth(&self, node_idx: usize) -> usize {
        let mut depth = 0;
        let mut current = self.node_parent.get(&node_idx).copied();
        while let Some(parent) = current {
            depth += 1;
            if depth > self.node_parent.len() {
                break;
            }
            current = self.node_parent.get(&parent).copied();
        }
        depth
    }

    fn animation_target_nodes(&self) -> HashSet<usize> {
        if !self.settings.import_animations {
            return HashSet::new();
        }

        let mut animated_nodes = HashSet::new();
        for animation in self.document.animations() {
            for channel in animation.channels() {
                let property = channel.target().property();
                if matches!(
                    property,
                    Property::Translation | Property::Rotation | Property::Scale
                ) || (self.settings.import_morphs && property == Property::MorphTargetWeights)
                {
                    animated_nodes.insert(channel.target().node().index());
                }
            }
        }
        animated_nodes
    }

    fn bind_skeleton_nodes(&mut self) {
        let Some(skeleton) = self.doc.skeleton.as_mut() else {
            return;
        };
        skeleton
            .model_node_indices
            .resize(skeleton.bone_names.len(), None);
        skeleton
            .model_node_import_scales
            .resize(skeleton.bone_names.len(), 1.0);
        for (&source_node, &bone) in &self.bone_index {
            let Some(&model_node) = self.node_index.get(&source_node) else {
                continue;
            };
            if let Some(slot) = skeleton.model_node_indices.get_mut(bone as usize) {
                *slot = Some(model_node);
            }
        }
    }
}

    // -- Nodes -----------------------------------------------------------
