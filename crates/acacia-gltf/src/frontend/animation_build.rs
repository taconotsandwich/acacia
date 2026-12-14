use std::collections::{HashMap, HashSet};

use acacia_model_import::{ModelAnimation, ModelBoneTrack, ModelMorphTrack};
use gltf::animation::Property;
use gltf::animation::util::ReadOutputs;

use super::Builder;
use super::animation_sampling::{
    BoneAccum, MorphAccum, RawQuat, RawVec3, finalize_bone_track, finalize_morph_tracks, interp_of,
};
use super::helpers::{anim_name, morph_target_names};

impl<'a> Builder<'a> {
    pub(super) fn build_animations(&mut self) {
        if !self.settings.import_animations || self.doc.skeleton.is_none() {
            return;
        }
        let document = self.document;
        let buffers = self.buffers;
        let sample_rate = self.settings.animation_sample_rate;
        let looping = self.settings.animation_loop;
        let cubic_mode = self.settings.cubic_spline;
        let animations: Vec<gltf::Animation<'a>> = document.animations().collect();

        for (anim_index, anim) in animations.iter().enumerate() {
            let mut bone_accums: HashMap<u16, BoneAccum> = HashMap::new();
            let mut morph_accums: Vec<MorphAccum> = Vec::new();
            let mut duration = 0.0f32;

            for channel in anim.channels() {
                let target = channel.target();
                let node_idx = target.node().index();
                let interp = interp_of(channel.sampler().interpolation());
                let reader = channel.reader(|b| buffers.get(b.index()).map(|d| d.0.as_slice()));
                let times: Vec<f32> = match reader.read_inputs() {
                    Some(iter) => iter.collect(),
                    None => continue,
                };
                if let Some(&last) = times.last() {
                    duration = duration.max(last);
                }
                let property = target.property();
                match property {
                    Property::Translation | Property::Rotation | Property::Scale => {
                        let bone = match self.bone_index.get(&node_idx) {
                            Some(&bone) => bone,
                            None => {
                                self.diagnostics.push(
                                    "an animation channel targets a node that is not a skeleton \
                                     bone; the channel was skipped"
                                        .to_string(),
                                );
                                continue;
                            }
                        };
                        let Some(outputs) = reader.read_outputs() else {
                            continue;
                        };
                        let accum = bone_accums.entry(bone).or_default();
                        match outputs {
                            ReadOutputs::Translations(iter) => {
                                accum.translation = Some(RawVec3 {
                                    times,
                                    values: iter.collect(),
                                    interp,
                                });
                            }
                            ReadOutputs::Scales(iter) => {
                                accum.scale = Some(RawVec3 {
                                    times,
                                    values: iter.collect(),
                                    interp,
                                });
                            }
                            ReadOutputs::Rotations(rotations) => {
                                accum.rotation = Some(RawQuat {
                                    times,
                                    values: rotations.into_f32().collect(),
                                    interp,
                                });
                            }
                            ReadOutputs::MorphTargetWeights(_) => {}
                        }
                    }
                    Property::MorphTargetWeights => {
                        if !self.settings.import_morphs {
                            continue;
                        }
                        let Some(ReadOutputs::MorphTargetWeights(weights)) = reader.read_outputs() else {
                            continue;
                        };
                        morph_accums.push(MorphAccum {
                            node_idx,
                            times,
                            weights: weights.into_f32().collect(),
                            interp,
                        });
                    }
                }
            }

            let mut bone_tracks: Vec<ModelBoneTrack> = bone_accums
                .into_iter()
                .map(|(bone, accum)| finalize_bone_track(bone, accum, sample_rate, cubic_mode))
                .collect();
            bone_tracks.sort_by_key(|track| track.bone_index);

            let mut morph_tracks: Vec<ModelMorphTrack> = Vec::new();
            for accum in &morph_accums {
                let names = self.morph_names_for_node(accum.node_idx);
                let Some(&target_bone_index) = self.bone_index.get(&accum.node_idx) else {
                    self.diagnostics.push(
                        "a morph animation channel targets a node that is not a skeleton bone; \
                         the channel was skipped"
                            .to_string(),
                    );
                    continue;
                };
                finalize_morph_tracks(
                    accum,
                    &names,
                    target_bone_index,
                    sample_rate,
                    cubic_mode,
                    &mut morph_tracks,
                );
            }
            morph_tracks.sort_by(|a, b| {
                a.target_name
                    .cmp(&b.target_name)
                    .then_with(|| a.target_bone_index.cmp(&b.target_bone_index))
            });

            if bone_tracks.is_empty() && morph_tracks.is_empty() {
                continue;
            }

            self.doc.animations.push(ModelAnimation {
                name: anim_name(anim, anim_index),
                duration,
                sample_rate,
                looping,
                bone_tracks,
                morph_tracks,
            });
        }
    }

    fn morph_names_for_node(&self, node_idx: usize) -> Vec<String> {
        let document = self.document;
        document
            .nodes()
            .nth(node_idx)
            .and_then(|node| node.mesh())
            .map(|mesh| morph_target_names(&mesh))
            .unwrap_or_default()
    }

    // -- Diagnostics -----------------------------------------------------

    pub(super) fn build_diagnostics(&mut self) {
        let document = self.document;
        let required: HashSet<String> = document.extensions_required().map(|ext| ext.to_string()).collect();
        let used: HashSet<String> = document.extensions_used().map(|ext| ext.to_string()).collect();
        for ext in ["KHR_draco_mesh_compression", "EXT_meshopt_compression"] {
            if used.contains(ext) || required.contains(ext) {
                self.diagnostics.push(format!(
                    "the {ext} mesh-compression extension is present; Acacia does not decode it, \
                     so affected primitives are skipped"
                ));
            }
        }

        let mut diagnostics = std::mem::take(&mut self.diagnostics);
        diagnostics.sort();
        diagnostics.dedup();
        self.doc.diagnostics = diagnostics;
        self.doc.diagnostics_name = "gltf-import".to_string();
    }
}

// -- Scene traversal -----------------------------------------------------
