/// Presentation-only history. No graph cursor, event or gameplay state lives here.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
struct AnimationPoseHistory {
    initialized: bool,
    previous: Vec<BoneTransform>,
    current: Vec<BoneTransform>,
    previous_morphs: Vec<(String, f32)>,
    current_morphs: Vec<(String, f32)>,
}

impl AnimationPoseHistory {
    fn clear(&mut self) {
        self.initialized = false;
        self.previous.clear();
        self.current.clear();
        self.previous_morphs.clear();
        self.current_morphs.clear();
    }

    fn commit(
        &mut self,
        pose: &PoseOutput,
        morphs: Option<&MorphWeights>,
        mode: AnimationUpdateMode,
    ) {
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

    fn present_morphs(&self, morphs: &MorphWeights, alpha: f32, output: &mut Vec<(String, f32)>) {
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

    fn present(&self, pose: &PoseOutput, alpha: f32, output: &mut Vec<BoneTransform>) {
        // An external pose edit invalidates this history; never hide that edit.
        if self.current != pose.local_transforms || self.previous.len() != self.current.len() {
            output.clone_from(&pose.local_transforms);
            return;
        }
        output.resize(self.current.len(), BoneTransform::IDENTITY);
        for ((output, previous), current) in
            output.iter_mut().zip(&self.previous).zip(&self.current)
        {
            *output = BoneTransform {
                translation: previous.translation.lerp(current.translation, alpha),
                rotation: previous.rotation.slerp(current.rotation, alpha).normalize(),
                scale: previous.scale.lerp(current.scale, alpha),
            };
        }
    }
}

fn interpolation_alpha(fixed: Option<&FixedTimestep>) -> f32 {
    fixed
        .filter(|fixed| fixed.fixed_delta_secs.is_finite() && fixed.fixed_delta_secs > 0.0)
        .map_or(1.0, |fixed| {
            (fixed.accumulator / fixed.fixed_delta_secs).clamp(0.0, 1.0)
        })
}
