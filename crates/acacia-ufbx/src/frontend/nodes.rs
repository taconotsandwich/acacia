use std::collections::HashMap;

use acacia_core::NodePose3D;
use acacia_model_import::{ModelInfluence, ModelMesh, ModelSkin, NodeAttachment, compute_bind_correction};
use glam::Mat4;
use ufbx::{BlendShape, Mesh, Node};

use super::Builder;
use super::mesh_helpers::{
    VertexKey, build_morph, camera_to_model, light_to_model, matrix_to_mat4, transform_to_model,
};
use super::texture_helpers::node_name;

impl<'a> Builder<'a> {
    pub(super) fn build_nodes(&mut self) {
        let scene = self.scene;
        let nodes: Vec<&Node> = (&scene.nodes).into_iter().filter(|n| !n.is_root).collect();
        for &node in &nodes {
            let id = node.element.element_id;
            let parent = node.parent.as_ref().and_then(|p| {
                if p.is_root {
                    None
                } else {
                    self.node_index.get(&p.element.element_id).copied()
                }
            });
            let name = node_name(node);
            // A bone's node has to rest where the skeleton says it rests, so the
            // two agree before any animation plays; everything else keeps its
            // scene transform.
            let transform = self
                .bone_rest_transform
                .get(&id)
                .copied()
                .unwrap_or_else(|| transform_to_model(node.local_transform));

            let attachment = if let Some(mesh_ref) = &node.mesh {
                let mesh: &Mesh = mesh_ref.as_ref();
                let splits = self.get_or_build_mesh(mesh);
                if splits.len() > 1 {
                    // Multi-material meshes become a plain parent node with one
                    // child per material split; `node_build` renders one mesh
                    // per node.
                    let primary = self.doc.push_node(
                        name.clone(),
                        format!("model/{id}"),
                        transform,
                        parent,
                        NodeAttachment::None,
                    );
                    self.node_index.insert(id, primary);
                    for (slot, &mesh_index) in splits.iter().enumerate() {
                        self.doc.push_node(
                            format!("{name} Material {slot}"),
                            format!("model/{id}/material/{slot}"),
                            NodePose3D::IDENTITY,
                            Some(primary),
                            NodeAttachment::Mesh { mesh: mesh_index },
                        );
                    }
                    continue;
                }
                match splits.first() {
                    Some(&mesh_index) => NodeAttachment::Mesh { mesh: mesh_index },
                    None => NodeAttachment::None,
                }
            } else if let Some(light_ref) = &node.light {
                NodeAttachment::Light(light_to_model(light_ref.as_ref()))
            } else if let Some(camera_ref) = &node.camera {
                NodeAttachment::Camera(camera_to_model(camera_ref.as_ref()))
            } else {
                NodeAttachment::None
            };

            let primary = self
                .doc
                .push_node(name, format!("model/{id}"), transform, parent, attachment);
            self.node_index.insert(id, primary);
        }
    }

    // -- Meshes ----------------------------------------------------------

    fn get_or_build_mesh(&mut self, mesh: &Mesh) -> Vec<usize> {
        let key = mesh.element.element_id;
        if let Some(existing) = self.mesh_cache.get(&key) {
            return existing.clone();
        }
        let splits = self.build_mesh_splits(mesh);
        self.mesh_cache.insert(key, splits.clone());
        splits
    }

    fn build_mesh_splits(&mut self, mesh: &Mesh) -> Vec<usize> {
        let slot_count = mesh.materials.len().max(1);
        let has_face_material = !mesh.face_material.is_empty();
        let mut result = Vec::new();
        for slot in 0..slot_count {
            if let Some(index) = self.build_single_mesh(mesh, slot, slot_count, has_face_material) {
                result.push(index);
            }
        }
        result
    }

    fn build_single_mesh(
        &mut self,
        mesh: &Mesh,
        slot: usize,
        slot_count: usize,
        has_face_material: bool,
    ) -> Option<usize> {
        let settings = self.settings;
        if mesh.max_face_triangles == 0 {
            return None;
        }
        let uv_set_count = mesh.uv_sets.len();
        let has_color = !mesh.color_sets.is_empty();
        let mut tri_buf = vec![0u32; mesh.max_face_triangles * 3];

        let mut positions: Vec<[f32; 3]> = Vec::new();
        let mut normals: Vec<[f32; 3]> = Vec::new();
        let mut uv_sets: Vec<Vec<[f32; 2]>> = vec![Vec::new(); uv_set_count];
        let mut colors: Vec<acacia_core::Color> = Vec::new();
        let mut indices: Vec<u32> = Vec::new();
        let mut control_points: Vec<u32> = Vec::new();
        let mut dedup: HashMap<VertexKey, u32> = HashMap::new();

        for (face_index, face) in mesh.faces.iter().enumerate() {
            let effective_slot = if slot_count <= 1 {
                0
            } else if has_face_material {
                mesh.face_material[face_index] as usize
            } else {
                0
            };
            if effective_slot != slot {
                continue;
            }
            let tri_count = mesh.triangulate_face(&mut tri_buf, *face) as usize;
            for &corner in &tri_buf[..tri_count * 3] {
                let corner = corner as usize;
                let cp = mesh.vertex_indices[corner];
                let p = mesh.vertex_position[corner];
                let position = [p.x as f32, p.y as f32, p.z as f32];
                let normal = if mesh.vertex_normal.exists {
                    let n = mesh.vertex_normal[corner];
                    [n.x as f32, n.y as f32, n.z as f32]
                } else {
                    [0.0, 0.0, 0.0]
                };
                let mut uvs: Vec<[f32; 2]> = Vec::with_capacity(uv_set_count);
                for uv_set in &mesh.uv_sets {
                    if uv_set.vertex_uv.exists {
                        let uv = uv_set.vertex_uv[corner];
                        // ufbx keeps FBX/OBJ V-up; Acacia texture rows are V-down.
                        let canonical_v = 1.0 - uv.y as f32;
                        let v = if settings.flip_uv_v {
                            1.0 - canonical_v
                        } else {
                            canonical_v
                        };
                        uvs.push([uv.x as f32, v]);
                    } else {
                        uvs.push([0.0, 0.0]);
                    }
                }
                let color = if has_color && mesh.color_sets[0].vertex_color.exists {
                    let c = mesh.color_sets[0].vertex_color[corner];
                    [c.x as f32, c.y as f32, c.z as f32, c.w as f32]
                } else {
                    [1.0, 1.0, 1.0, 1.0]
                };

                let key = VertexKey::new(cp, position, normal, &uvs, has_color, color);
                let index = *dedup.entry(key).or_insert_with(|| {
                    let index = positions.len() as u32;
                    positions.push(position);
                    normals.push(normal);
                    for (set, uv) in uvs.iter().enumerate() {
                        uv_sets[set].push(*uv);
                    }
                    if has_color {
                        colors.push(acacia_core::engine::color(color[0], color[1], color[2], color[3]));
                    }
                    control_points.push(cp);
                    index
                });
                indices.push(index);
            }
        }

        if indices.is_empty() {
            return None;
        }

        let material_slot = mesh
            .materials
            .get(slot)
            .map(|m| m.element.element_id)
            .and_then(|eid| self.material_index.get(&eid).copied());

        let skin = self.build_skin(mesh, &control_points);
        let morph_targets = self.build_morphs(mesh, &control_points);

        let index = self.doc.meshes.len();
        self.doc.meshes.push(ModelMesh {
            positions,
            normals,
            uv_sets,
            colors,
            tangents: Vec::new(),
            indices,
            material_slot,
            skin,
            morph_targets,
        });
        Some(index)
    }

    fn build_skin(&mut self, mesh: &Mesh, control_points: &[u32]) -> Option<usize> {
        if !self.settings.import_skinning || self.doc.skeleton.is_none() || mesh.skin_deformers.is_empty() {
            return None;
        }
        let cp_influences = self.control_point_influences(mesh);
        let mut skin = ModelSkin::default();
        for &cp in control_points {
            let mut joints = Vec::new();
            let mut weights = Vec::new();
            if let Some(list) = cp_influences.get(cp as usize) {
                for &(bone, weight) in list {
                    joints.push(bone);
                    weights.push(weight);
                }
            }
            skin.influences.push(ModelInfluence { joints, weights });
        }
        skin.set_bind_correction(self.bind_correction(mesh));
        let index = self.doc.skins.len();
        self.doc.skins.push(skin);
        Some(index)
    }

    /// This mesh's bind pose expressed relative to the skeleton's.
    ///
    /// FBX stores one cluster per (bone, mesh) pair, so a file with several
    /// skinned meshes carries several inverse-bind matrices per bone; the
    /// skeleton keeps only the first one seen. Entry `j` is
    /// `skeleton_inverse_bind[j].inverse() * mesh_inverse_bind[j]`, which the
    /// runtime right-multiplies onto the shared skinning matrix to recover this
    /// mesh's own bind pose. Bones this mesh does not skin get identity.
    fn bind_correction(&mut self, mesh: &Mesh) -> Vec<Mat4> {
        let key = mesh.element.element_id;
        if let Some(existing) = self.bind_correction_cache.get(&key) {
            return existing.clone();
        }
        let Some(skeleton) = self.doc.skeleton.as_ref() else {
            return Vec::new();
        };
        let bone_index = &self.bone_index;
        let correction = compute_bind_correction(
            &skeleton.inverse_bind_matrices,
            mesh.skin_deformers.iter().flat_map(|deformer| {
                deformer.clusters.iter().filter_map(|cluster| {
                    let bone = cluster.bone_node.as_ref()?;
                    let &bone_idx = bone_index.get(&bone.element.element_id)?;
                    Some((bone_idx, matrix_to_mat4(cluster.geometry_to_bone)))
                })
            }),
        );
        self.bind_correction_cache.insert(key, correction.clone());
        correction
    }

    fn control_point_influences(&mut self, mesh: &Mesh) -> Vec<Vec<(u16, f32)>> {
        let key = mesh.element.element_id;
        if let Some(existing) = self.cp_influences_cache.get(&key) {
            return existing.clone();
        }
        let mut influences: Vec<Vec<(u16, f32)>> = vec![Vec::new(); mesh.vertices.len()];
        for deformer in &mesh.skin_deformers {
            for cluster in &deformer.clusters {
                let Some(bone) = &cluster.bone_node else {
                    continue;
                };
                let Some(&bone_idx) = self.bone_index.get(&bone.element.element_id) else {
                    continue;
                };
                let count = cluster.vertices.len().min(cluster.weights.len());
                for i in 0..count {
                    let cp = cluster.vertices[i] as usize;
                    let weight = cluster.weights[i] as f32;
                    if weight == 0.0 {
                        continue;
                    }
                    if let Some(slot) = influences.get_mut(cp) {
                        slot.push((bone_idx, weight));
                    }
                }
            }
        }
        self.cp_influences_cache.insert(key, influences.clone());
        influences
    }

    fn build_morphs(&mut self, mesh: &Mesh, control_points: &[u32]) -> Vec<usize> {
        let mut targets = Vec::new();
        if !self.settings.import_morphs || mesh.blend_deformers.is_empty() {
            return targets;
        }
        for deformer in &mesh.blend_deformers {
            for channel in &deformer.channels {
                let Some(shape) = &channel.target_shape else {
                    continue;
                };
                let shape: &BlendShape = shape.as_ref();
                if let Some(morph) = build_morph(channel, shape, control_points) {
                    let index = self.doc.morphs.len();
                    self.doc.morphs.push(morph);
                    targets.push(index);
                }
            }
        }
        targets
    }
}

// -- Animation -------------------------------------------------------
