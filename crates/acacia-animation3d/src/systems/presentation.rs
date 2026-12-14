#[cfg(any(test, feature = "runtime-render"))]
use acacia_ecs::FixedTimestep;

use crate::components::PoseOutput;
use crate::morph::MorphWeights;
use crate::skeleton::BoneTransform;
use crate::update_mode::AnimationUpdateMode;

/// Presentation-only history. No graph cursor, event or gameplay state lives here.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct AnimationPoseHistory {
    pub(super) initialized: bool,
    pub(super) previous: Vec<BoneTransform>,
    pub(super) current: Vec<BoneTransform>,
    pub(super) previous_morphs: Vec<(String, f32)>,
    pub(super) current_morphs: Vec<(String, f32)>,
}

impl AnimationPoseHistory {
    pub(super) fn clear(&mut self) {
        self.initialized = false;
        self.previous.clear();
        self.current.clear();
        self.previous_morphs.clear();
        self.current_morphs.clear();
    }

    pub(super) fn commit(&mut self, pose: &PoseOutput, morphs: Option<&MorphWeights>, mode: AnimationUpdateMode) {
        if mode != AnimationUpdateMode::Fixed {
            self.clear();
            return;
        }
        if !self.initialized || self.current.len() != pose.local_transforms.len() {
            self.current.clone_from(&pose.local_transforms);
            self.current_morphs = morphs.map_or_else(Vec::new, |morphs| morphs.weights.clone());
        }
        self.previous.clone_from(&self.current);
        self.previous_morphs.clone_from(&self.current_morphs);
        self.current.clone_from(&pose.local_transforms);
        self.current_morphs.clear();
        if let Some(morphs) = morphs {
            self.current_morphs.extend_from_slice(&morphs.weights);
        }
        self.initialized = true;
    }

    pub(super) fn present_morphs(&self, morphs: &MorphWeights, alpha: f32, output: &mut Vec<(String, f32)>) {
        if self.current_morphs != morphs.weights {
            output.clone_from(&morphs.weights);
            return;
        }
        output.clear();
        for (name, current) in &self.current_morphs {
            let previous = self
                .previous_morphs
                .iter()
                .find(|(key, _)| key == name)
                .map_or(0.0, |(_, value)| *value);
            output.push((name.clone(), previous + (current - previous) * alpha));
        }
        for (name, previous) in &self.previous_morphs {
            if !self.current_morphs.iter().any(|(key, _)| key == name) {
                output.push((name.clone(), previous * (1.0 - alpha)));
            }
        }
    }

    #[cfg(any(test, feature = "runtime-render"))]
    pub(super) fn present(&self, pose: &PoseOutput, alpha: f32, output: &mut Vec<BoneTransform>) {
        // An external pose edit invalidates this history; never hide that edit.
        if self.current != pose.local_transforms || self.previous.len() != self.current.len() {
            output.clone_from(&pose.local_transforms);
            return;
        }
        output.resize(self.current.len(), BoneTransform::IDENTITY);
        for ((output, previous), current) in output.iter_mut().zip(&self.previous).zip(&self.current) {
            *output = blend_bone(previous, current, alpha);
        }
    }

    /// Before a cadenced evaluation: the previous pose becomes the pose drawn
    /// the frame before, at `alpha` between previous and current, so the drawn
    /// pose never jumps when the evaluation lands.
    pub(super) fn hold_drawn(&mut self, pose: &PoseOutput, morphs: Option<&MorphWeights>, alpha: f32) {
        let interpolated =
            alpha < 1.0 && self.current == pose.local_transforms && self.previous.len() == self.current.len();
        if interpolated {
            for (previous, current) in self.previous.iter_mut().zip(&self.current) {
                *previous = blend_bone(previous, current, alpha);
            }
        } else {
            self.previous.clone_from(&pose.local_transforms);
        }
        match morphs {
            Some(morphs) if alpha < 1.0 => {
                let mut drawn = Vec::with_capacity(self.current_morphs.len());
                self.present_morphs(morphs, alpha, &mut drawn);
                self.previous_morphs = drawn;
            }
            Some(morphs) => self.previous_morphs.clone_from(&morphs.weights),
            None => self.previous_morphs.clear(),
        }
    }

    /// After a cadenced evaluation: its pose becomes current. A restart also
    /// draws from it, with nothing to interpolate from.
    pub(super) fn push_cadenced(&mut self, pose: &PoseOutput, morphs: Option<&MorphWeights>, restart: bool) {
        self.current.clone_from(&pose.local_transforms);
        self.current_morphs.clear();
        if let Some(morphs) = morphs {
            self.current_morphs.extend_from_slice(&morphs.weights);
        }
        if restart {
            self.previous.clone_from(&self.current);
            self.previous_morphs.clone_from(&self.current_morphs);
        }
        self.initialized = true;
    }
}

pub(super) fn blend_bone(previous: &BoneTransform, current: &BoneTransform, alpha: f32) -> BoneTransform {
    BoneTransform {
        translation: previous.translation.lerp(current.translation, alpha),
        rotation: previous.rotation.slerp(current.rotation, alpha).normalize(),
        scale: previous.scale.lerp(current.scale, alpha),
    }
}

#[cfg(any(test, feature = "runtime-render"))]
pub(super) fn interpolation_alpha(fixed: Option<&FixedTimestep>) -> f32 {
    fixed
        .filter(|fixed| fixed.fixed_delta_secs.is_finite() && fixed.fixed_delta_secs > 0.0)
        .map_or(1.0, |fixed| {
            (fixed.accumulator / fixed.fixed_delta_secs).clamp(0.0, 1.0)
        })
}
