use std::collections::HashMap;

use acacia_core::engine::ToScript;
use acacia_curve::{CurveInterpolation, CurveKey};
use acacia_model_import::{ModelAnimation, ModelBoneTrack, ModelMorphTrack};
use ufbx::BakeOpts;

use super::mesh_helpers::{quatf, vec3f};
use super::texture_helpers::{
    blend_channel_name, is_supported_texture_reference, is_weight_prop, mesh_diagnostic_name, stack_name,
};
use super::{Builder, referenced_texture_files};

impl<'a> Builder<'a> {
    pub(super) fn build_animations(&mut self) {
        let settings = self.settings;
        if !settings.import_animations || self.doc.skeleton.is_none() {
            return;
        }
        let scene = self.scene;

        let mut channel_names: HashMap<u32, String> = HashMap::new();
        if settings.import_morphs {
            for channel in &scene.blend_channels {
                channel_names.insert(channel.element.element_id, blend_channel_name(channel));
            }
        }
        let mut channel_target_bones: HashMap<u32, Vec<u16>> = HashMap::new();
        for mesh in &scene.meshes {
            let mut target_bones: Vec<u16> = mesh
                .element
                .instances
                .iter()
                .filter_map(|node| self.bone_index.get(&node.element.element_id).copied())
                .collect();
            target_bones.sort_unstable();
            target_bones.dedup();
            if target_bones.is_empty() {
                continue;
            }
            for deformer in &mesh.blend_deformers {
                for channel in &deformer.channels {
                    channel_target_bones
                        .entry(channel.element.element_id)
                        .or_default()
                        .extend(target_bones.iter().copied());
                }
            }
        }
        for target_bones in channel_target_bones.values_mut() {
            target_bones.sort_unstable();
            target_bones.dedup();
        }

        let stacks: Vec<&ufbx::AnimStack> = (&scene.anim_stacks).into_iter().collect();
        for stack in stacks {
            let opts = BakeOpts {
                resample_rate: settings.animation_sample_rate as f64,
                ..Default::default()
            };
            let baked = match ufbx::bake_anim(scene, stack.anim.as_ref(), opts) {
                Ok(baked) => baked,
                Err(_) => continue,
            };
            let baked: &ufbx::BakedAnim = &baked;

            let mut bone_tracks = Vec::new();
            for node in &baked.nodes {
                let Some(&bone_index) = self.bone_index.get(&node.element_id) else {
                    continue;
                };
                bone_tracks.push(ModelBoneTrack {
                    bone_index,
                    translations: node
                        .translation_keys
                        .iter()
                        .map(|k| CurveKey::new(k.time as f32, vec3f(k.value).to_script()))
                        .collect(),
                    rotations: node
                        .rotation_keys
                        .iter()
                        .map(|k| CurveKey::new(k.time as f32, quatf(k.value).to_script()))
                        .collect(),
                    scales: node
                        .scale_keys
                        .iter()
                        .map(|k| CurveKey::new(k.time as f32, vec3f(k.value).to_script()))
                        .collect(),
                    interpolation: CurveInterpolation::Linear,
                });
            }
            bone_tracks.sort_by_key(|track| track.bone_index);

            let mut morph_tracks = Vec::new();
            if settings.import_morphs {
                for element in &baked.elements {
                    let Some(name) = channel_names.get(&element.element_id) else {
                        continue;
                    };
                    let prop = element
                        .props
                        .iter()
                        .find(|p| is_weight_prop(p.name.as_ref()))
                        .or_else(|| element.props.first());
                    let Some(prop) = prop else {
                        continue;
                    };
                    let weights: Vec<CurveKey<f32>> = prop
                        .keys
                        .iter()
                        .map(|k| CurveKey::new(k.time as f32, k.value.x as f32))
                        .collect();
                    let Some(target_bones) = channel_target_bones
                        .get(&element.element_id)
                        .filter(|bones| !bones.is_empty())
                    else {
                        self.doc.diagnostics.push(format!(
                            "morph animation channel '{name}' has no scoped target mesh; the \
                             channel was skipped"
                        ));
                        continue;
                    };
                    for &target_bone_index in target_bones {
                        morph_tracks.push(ModelMorphTrack {
                            target_name: name.clone(),
                            target_bone_index,
                            weights: weights.clone(),
                            interpolation: CurveInterpolation::Linear,
                        });
                    }
                }
                morph_tracks.sort_by(|a, b| {
                    a.target_name
                        .cmp(&b.target_name)
                        .then(a.target_bone_index.cmp(&b.target_bone_index))
                });
            }

            if bone_tracks.is_empty() && morph_tracks.is_empty() {
                continue;
            }

            self.doc.animations.push(ModelAnimation {
                name: stack_name(stack),
                duration: baked.playback_duration as f32,
                sample_rate: settings.animation_sample_rate,
                looping: settings.animation_loop,
                bone_tracks,
                morph_tracks,
            });
        }
    }

    // -- Diagnostics -----------------------------------------------------

    pub(super) fn build_diagnostics(&mut self) {
        let settings = self.settings;
        let scene = self.scene;
        let mut diagnostics = std::mem::take(&mut self.doc.diagnostics);
        for mesh in &scene.meshes {
            let name = mesh_diagnostic_name(mesh);
            let uv_layers = mesh.uv_sets.len();
            if uv_layers > 1 {
                diagnostics.push(format!(
                    "mesh '{name}' has {uv_layers} UV sets; Acacia preserves all sets in the mesh asset and the default material pipeline samples UV0"
                ));
            }
            if !mesh.color_sets.is_empty() {
                diagnostics.push(format!(
                    "mesh '{name}' has vertex colors; Acacia preserves them in the mesh asset and default material shaders multiply them into the surface color"
                ));
            }
            if !settings.import_morphs && !mesh.blend_deformers.is_empty() {
                diagnostics.push(format!("mesh '{name}' has blend shapes but import_morphs is disabled"));
            }
        }
        for reference in referenced_texture_files(scene) {
            if !is_supported_texture_reference(&reference) {
                diagnostics.push(format!(
                    "texture reference '{reference}' uses an extension outside the built-in image importer set"
                ));
            }
        }
        diagnostics.sort();
        diagnostics.dedup();
        self.doc.diagnostics = diagnostics;
        self.doc.diagnostics_name = self.diagnostics_name.to_string();
    }
}
