impl<'a> Builder<'a> {
    fn build_skeleton(&mut self) {
        let settings = self.settings;
        if !(settings.import_skinning || settings.import_animations) {
            return;
        }
        let scene = self.scene;

        let mut is_bone: HashSet<u32> = HashSet::new();
        for node in &scene.nodes {
            if node.bone.is_some() {
                is_bone.insert(node.element.element_id);
            }
        }
        for cluster in &scene.skin_clusters {
            if let Some(bone) = &cluster.bone_node {
                is_bone.insert(bone.element.element_id);
            }
        }
        let (animated_nodes, has_morph_animation) = self.animation_target_nodes();
        is_bone.extend(animated_nodes);
        let seeds: Vec<u32> = is_bone.iter().copied().collect();
        for seed in seeds {
            let Some(node) = scene
                .nodes
                .iter()
                .find(|node| node.element.element_id == seed)
            else {
                continue;
            };
            let mut current = node.parent.as_ref();
            while let Some(parent) = current {
                if parent.is_root {
                    break;
                }
                is_bone.insert(parent.element.element_id);
                current = parent.parent.as_ref();
            }
        }
        if is_bone.is_empty() && !has_morph_animation {
            return;
        }

        // `geometry_to_bone` is the inverse bind matrix; take the first cluster
        // seen per bone. A bone skinning several meshes has one cluster per mesh
        // and those matrices can differ, so this palette is only the reference
        // frame: each mesh's own bind pose is preserved as a
        // `ModelSkin::bind_correction` relative to it (see
        // `Builder::bind_correction`).
        let mut inverse_bind: HashMap<u32, Mat4> = HashMap::new();
        for cluster in &scene.skin_clusters {
            if let Some(bone) = &cluster.bone_node {
                inverse_bind
                    .entry(bone.element.element_id)
                    .or_insert_with(|| matrix_to_mat4(cluster.geometry_to_bone));
            }
        }

        // The node transforms hold the scene's *current* pose while the clusters
        // hold the *bind* pose, so the rest pose has to be rebuilt from the bind
        // pose: the runtime palette is `model_space * inverse_bind`, which is
        // only neutral at rest when both sides come from the same pose.
        let bind_world = self.bind_world_matrices();

        // `scene.nodes` is depth-first, root first, so parents are always
        // assigned before their children.
        let mut skeleton = ModelSkeleton::default();
        let mut rest_world: Vec<Mat4> = Vec::new();
        for node in &scene.nodes {
            let id = node.element.element_id;
            if !is_bone.contains(&id) {
                continue;
            }
            let bone_idx = skeleton.bone_names.len() as u16;
            self.bone_index.insert(id, bone_idx);
            skeleton.bone_names.push(bone_name(node));
            let parent = nearest_bone_parent(node, &is_bone, &self.bone_index);
            let parent_world = if parent < 0 {
                Mat4::IDENTITY
            } else {
                rest_world[parent as usize]
            };
            let (rest, world) = match bind_world.get(&id) {
                Some(&world) => {
                    let (scale, rotation, translation) =
                        (parent_world.inverse() * world).to_scale_rotation_translation();
                    (
                        ModelBoneTransform {
                            translation,
                            rotation,
                            scale,
                        },
                        world,
                    )
                }
                // Nothing binds this bone, so its scene pose is the only pose on
                // offer; keep the world it contributes on that same pose so the
                // bound bones below it still land in the right frame.
                None => (
                    transform_to_bone(node.local_transform),
                    parent_world * matrix_to_mat4(node.node_to_parent),
                ),
            };
            rest_world.push(world);
            // `build_nodes` re-emits this so the node tree agrees with the
            // skeleton about where a bone rests.
            self.bone_rest_transform.insert(
                id,
                ModelTransform {
                    position: rest.translation.to_array(),
                    rotation: rest.rotation.to_array(),
                    scale: rest.scale.to_array(),
                },
            );
            skeleton.parent_indices.push(parent);
            skeleton.rest_pose.push(rest);
            skeleton
                .inverse_bind_matrices
                .push(inverse_bind.get(&id).copied().unwrap_or(Mat4::IDENTITY));
            skeleton.model_node_indices.push(None);
            skeleton.model_node_import_scales.push(1.0);
        }
        if skeleton.bone_names.is_empty() && has_morph_animation {
            skeleton.bone_names.push("ModelRoot".to_string());
            skeleton.parent_indices.push(-1);
            skeleton.rest_pose.push(ModelBoneTransform::default());
            skeleton.inverse_bind_matrices.push(Mat4::IDENTITY);
            skeleton.model_node_indices.push(None);
            skeleton.model_node_import_scales.push(1.0);
        }
        self.doc.skeleton = Some(skeleton);
    }

    /// Each bone's bind-time world matrix, keyed by node `element_id`.
    ///
    /// Clusters win over the file's `BindPose` elements because the inverse bind
    /// matrix comes from the cluster too, so only the cluster's own
    /// `bind_to_world` is guaranteed to invert it. The bind pose then names the
    /// bones no cluster deforms -- leaf tips, in-between joints -- which would
    /// otherwise fall back to their scene pose and drag their subtree with them.
    fn bind_world_matrices(&self) -> HashMap<u32, Mat4> {
        let mut bind: HashMap<u32, Mat4> = HashMap::new();
        for cluster in &self.scene.skin_clusters {
            if let Some(bone) = &cluster.bone_node {
                bind.entry(bone.element.element_id)
                    .or_insert_with(|| matrix_to_mat4(cluster.bind_to_world));
            }
        }
        for pose in &self.scene.poses {
            if !pose.is_bind_pose {
                continue;
            }
            for bone_pose in &pose.bone_poses {
                bind.entry(bone_pose.bone_node.element.element_id)
                    .or_insert_with(|| matrix_to_mat4(bone_pose.bone_to_world));
            }
        }
        bind
    }

    fn animation_target_nodes(&self) -> (HashSet<u32>, bool) {
        let settings = self.settings;
        if !settings.import_animations {
            return (HashSet::new(), false);
        }

        let morph_channels: HashSet<u32> = if settings.import_morphs {
            self.scene
                .blend_channels
                .iter()
                .map(|channel| channel.element.element_id)
                .collect()
        } else {
            HashSet::new()
        };
        let mut animated_nodes = HashSet::new();
        let mut animated_morph_channels = HashSet::new();
        for stack in &self.scene.anim_stacks {
            let opts = BakeOpts {
                resample_rate: settings.animation_sample_rate as f64,
                ..Default::default()
            };
            let Ok(baked) = ufbx::bake_anim(self.scene, stack.anim.as_ref(), opts) else {
                continue;
            };
            for node in &baked.nodes {
                if !node.translation_keys.is_empty()
                    || !node.rotation_keys.is_empty()
                    || !node.scale_keys.is_empty()
                {
                    animated_nodes.insert(node.element_id);
                }
            }
            for element in &baked.elements {
                if morph_channels.contains(&element.element_id)
                    && element.props.iter().any(|prop| !prop.keys.is_empty())
                {
                    animated_morph_channels.insert(element.element_id);
                }
            }
        }
        for mesh in &self.scene.meshes {
            for deformer in &mesh.blend_deformers {
                if !deformer
                    .channels
                    .iter()
                    .any(|channel| animated_morph_channels.contains(&channel.element.element_id))
                {
                    continue;
                }
                animated_nodes.extend(
                    mesh.element
                        .instances
                        .iter()
                        .map(|node| node.element.element_id),
                );
            }
        }
        (animated_nodes, !animated_morph_channels.is_empty())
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
