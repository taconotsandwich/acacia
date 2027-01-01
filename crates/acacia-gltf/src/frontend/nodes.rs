use acacia_core::NodePose3D;
use acacia_model_import::{ModelInfluence, ModelMesh, ModelMorph, ModelSkin, NodeAttachment, compute_bind_correction};
use glam::Mat4;
use gltf::mesh::Mode;

use super::Builder;
use super::helpers::{
    camera_to_model, fan_to_triangles, light_to_model, mesh_label, mode_name, morph_target_names, node_name,
    strip_to_triangles, transform_of,
};

impl<'a> Builder<'a> {
    pub(super) fn build_nodes(&mut self) {
        let document = self.document;
        let scale = self.settings.scale;
        let order = self.scene_order.clone();
        for node_idx in order {
            let Some(node) = document.nodes().nth(node_idx) else {
                continue;
            };
            let parent = self
                .node_parent
                .get(&node_idx)
                .and_then(|p| self.node_index.get(p).copied());
            let is_root = !self.node_parent.contains_key(&node_idx);
            let name = node_name(&node);
            let mut transform = transform_of(&node);
            if is_root && scale != 1.0 {
                transform.position *= scale;
                transform.scale *= scale;
            }

            let attachment = if let Some(mesh) = node.mesh() {
                let skin = node.skin();
                let meshes = self.get_or_build_mesh(&mesh, skin.as_ref());
                if meshes.len() > 1 {
                    // A multi-primitive mesh becomes a plain parent node with
                    // one child per primitive; `node_build` renders one mesh
                    // per node.
                    let parent_idx = self.doc.push_node(
                        name.clone(),
                        format!("node/{node_idx}"),
                        transform,
                        parent,
                        NodeAttachment::None,
                    );
                    self.node_index.insert(node_idx, parent_idx);
                    for (p, &mesh_index) in meshes.iter().enumerate() {
                        self.doc.push_node(
                            format!("{name} Primitive {p}"),
                            format!("node/{node_idx}/primitive/{p}"),
                            NodePose3D::IDENTITY,
                            Some(parent_idx),
                            NodeAttachment::Mesh { mesh: mesh_index },
                        );
                    }
                    continue;
                }
                match meshes.first() {
                    Some(&mesh_index) => NodeAttachment::Mesh { mesh: mesh_index },
                    None => NodeAttachment::None,
                }
            } else if let Some(light) = node.light() {
                NodeAttachment::Light(light_to_model(&light))
            } else if let Some(camera) = node.camera() {
                NodeAttachment::Camera(camera_to_model(&camera))
            } else {
                NodeAttachment::None
            };

            let doc_index = self
                .doc
                .push_node(name, format!("node/{node_idx}"), transform, parent, attachment);
            self.node_index.insert(node_idx, doc_index);
        }
    }

    // -- Meshes ----------------------------------------------------------

    fn get_or_build_mesh(&mut self, mesh: &gltf::Mesh<'a>, skin: Option<&gltf::Skin<'a>>) -> Vec<usize> {
        let key = (mesh.index(), skin.map(|s| s.index()));
        if let Some(existing) = self.mesh_cache.get(&key) {
            return existing.clone();
        }
        let target_names = morph_target_names(mesh);
        let label = mesh_label(mesh);
        let mut result = Vec::new();
        for primitive in mesh.primitives() {
            if let Some(index) = self.build_primitive(&primitive, skin, &target_names, &label) {
                result.push(index);
            }
        }
        self.mesh_cache.insert(key, result.clone());
        result
    }

    fn build_primitive(
        &mut self,
        primitive: &gltf::Primitive<'a>,
        skin: Option<&gltf::Skin<'a>>,
        target_names: &[String],
        label: &str,
    ) -> Option<usize> {
        let mode = primitive.mode();
        let buffers = self.buffers;
        let reader = primitive.reader(|b| buffers.get(b.index()).map(|d| d.0.as_slice()));

        let positions: Vec<[f32; 3]> = match reader.read_positions() {
            Some(iter) => iter.collect(),
            None => {
                self.diagnostics.push(format!(
                    "{label}: a primitive has no readable POSITION attribute (possibly \
                     compressed) and was skipped"
                ));
                return None;
            }
        };
        if positions.is_empty() {
            return None;
        }

        let base_indices: Vec<u32> = match reader.read_indices() {
            Some(indices) => indices.into_u32().collect(),
            None => (0..positions.len() as u32).collect(),
        };
        let indices = match mode {
            Mode::Triangles => base_indices,
            Mode::TriangleStrip => strip_to_triangles(&base_indices),
            Mode::TriangleFan => fan_to_triangles(&base_indices),
            other => {
                self.diagnostics.push(format!(
                    "{label}: a primitive uses {} topology, which Acacia does not import; \
                     it was skipped",
                    mode_name(other)
                ));
                return None;
            }
        };
        if indices.len() < 3 {
            return None;
        }

        let normals: Vec<[f32; 3]> = reader.read_normals().map(|iter| iter.collect()).unwrap_or_default();

        let flip_v = self.settings.flip_uv_v;
        let mut uv_sets: Vec<Vec<[f32; 2]>> = Vec::new();
        let mut set = 0;
        while let Some(iter) = reader.read_tex_coords(set) {
            uv_sets.push(
                iter.into_f32()
                    .map(|uv| if flip_v { [uv[0], 1.0 - uv[1]] } else { uv })
                    .collect(),
            );
            set += 1;
        }

        let colors: Vec<acacia_core::Color> = reader
            .read_colors(0)
            .map(|colors| {
                colors
                    .into_rgba_f32()
                    .map(|[r, g, b, a]| acacia_core::engine::color(r, g, b, a))
                    .collect()
            })
            .unwrap_or_default();
        let tangents: Vec<[f32; 4]> = reader.read_tangents().map(|iter| iter.collect()).unwrap_or_default();

        let material_slot = self.material_slot_for(&primitive.material());
        let skin_index = self.build_primitive_skin(&reader, positions.len(), skin);
        let morph_targets = self.build_primitive_morphs(&reader, target_names);

        let index = self.doc.meshes.len();
        self.doc.meshes.push(ModelMesh {
            positions,
            normals,
            uv_sets,
            colors,
            tangents,
            indices,
            material_slot,
            skin: skin_index,
            morph_targets,
        });
        Some(index)
    }

    fn build_primitive_skin<'s, F>(
        &mut self,
        reader: &gltf::mesh::Reader<'s, 'a, F>,
        vertex_count: usize,
        skin: Option<&gltf::Skin<'a>>,
    ) -> Option<usize>
    where
        F: Clone + Fn(gltf::Buffer<'s>) -> Option<&'a [u8]>,
    {
        if !self.settings.import_skinning || self.doc.skeleton.is_none() {
            return None;
        }
        let skin = skin?;
        reader.read_joints(0)?;

        let joint_bones: Vec<u16> = skin
            .joints()
            .map(|node| self.bone_index.get(&node.index()).copied().unwrap_or(0))
            .collect();

        let mut joint_sets: Vec<Vec<[u16; 4]>> = Vec::new();
        let mut weight_sets: Vec<Vec<[f32; 4]>> = Vec::new();
        let mut set = 0;
        while let (Some(joints), Some(weights)) = (reader.read_joints(set), reader.read_weights(set)) {
            joint_sets.push(joints.into_u16().collect());
            weight_sets.push(weights.into_f32().collect());
            set += 1;
        }

        let mut model_skin = ModelSkin::default();
        for vertex in 0..vertex_count {
            let mut joints = Vec::new();
            let mut weights = Vec::new();
            for group in 0..joint_sets.len() {
                let j = joint_sets[group].get(vertex).copied().unwrap_or([0; 4]);
                let w = weight_sets[group].get(vertex).copied().unwrap_or([0.0; 4]);
                for k in 0..4 {
                    if w[k] > 0.0 {
                        let bone = joint_bones.get(j[k] as usize).copied().unwrap_or(0);
                        joints.push(bone);
                        weights.push(w[k]);
                    }
                }
            }
            model_skin.influences.push(ModelInfluence { joints, weights });
        }
        model_skin.set_bind_correction(self.bind_correction(skin));
        let index = self.doc.skins.len();
        self.doc.skins.push(model_skin);
        Some(index)
    }

    /// This skin's bind pose expressed relative to the skeleton's.
    ///
    /// glTF gives every skin its own inverse-bind array, so a joint shared by
    /// several skins carries several matrices; the skeleton keeps only the first
    /// one seen. Entry `j` is
    /// `skeleton_inverse_bind[j].inverse() * skin_inverse_bind[j]`, which the
    /// runtime right-multiplies onto the shared skinning matrix to recover this
    /// skin's own bind pose. Joints outside this skin get identity.
    fn bind_correction(&mut self, skin: &gltf::Skin<'a>) -> Vec<Mat4> {
        let key = skin.index();
        if let Some(existing) = self.bind_correction_cache.get(&key) {
            return existing.clone();
        }
        let Some(skeleton) = self.doc.skeleton.as_ref() else {
            return Vec::new();
        };
        let buffers = self.buffers;
        let reader = skin.reader(|b| buffers.get(b.index()).map(|d| d.0.as_slice()));
        let skin_bind: Vec<Mat4> = reader
            .read_inverse_bind_matrices()
            .map(|iter| iter.map(|m| Mat4::from_cols_array_2d(&m)).collect())
            .unwrap_or_default();
        let bone_index = &self.bone_index;
        let correction = compute_bind_correction(
            &skeleton.inverse_bind_matrices,
            skin.joints().enumerate().filter_map(|(joint, node)| {
                let &bone_idx = bone_index.get(&node.index())?;
                let skin_ibm = skin_bind.get(joint).copied().unwrap_or(Mat4::IDENTITY);
                Some((bone_idx, skin_ibm))
            }),
        );
        self.bind_correction_cache.insert(key, correction.clone());
        correction
    }

    fn build_primitive_morphs<'s, F>(
        &mut self,
        reader: &gltf::mesh::Reader<'s, 'a, F>,
        target_names: &[String],
    ) -> Vec<usize>
    where
        F: Clone + Fn(gltf::Buffer<'s>) -> Option<&'a [u8]>,
    {
        let mut targets = Vec::new();
        if !self.settings.import_morphs {
            return targets;
        }
        for (target, (positions, normals, _tangents)) in reader.read_morph_targets().enumerate() {
            let position_deltas: Vec<[f32; 3]> = positions.map(|iter| iter.collect()).unwrap_or_default();
            if position_deltas.is_empty() {
                continue;
            }
            let normal_deltas: Vec<[f32; 3]> = normals.map(|iter| iter.collect()).unwrap_or_default();
            let name = target_names
                .get(target)
                .cloned()
                .unwrap_or_else(|| format!("Morph{target}"));
            let index = self.doc.morphs.len();
            self.doc.morphs.push(ModelMorph {
                name,
                default_weight: 0.0,
                position_deltas,
                normal_deltas,
            });
            targets.push(index);
        }
        targets
    }
}

// -- Animation -------------------------------------------------------
