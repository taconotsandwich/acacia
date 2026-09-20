use acacia_ecs::{Resource, World};

use crate::feature::{FeatureInfo, PipelineSlot, RenderFeature};
use crate::graph::RenderGraph;

/// Validation error when a feature's dependencies are not satisfied.
#[derive(Debug)]
pub enum PipelineValidationError {
    EmptyFeatureId,
    DuplicateFeatureId {
        feature_id: &'static str,
    },
    UnsatisfiedRequirement {
        feature_id: &'static str,
        missing: PipelineSlot,
    },
}

impl std::fmt::Display for PipelineValidationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PipelineValidationError::EmptyFeatureId => {
                write!(f, "Render pipeline contains a feature with an empty ID")
            }
            PipelineValidationError::DuplicateFeatureId { feature_id } => {
                write!(
                    f,
                    "Render pipeline contains duplicate feature ID \"{feature_id}\""
                )
            }
            PipelineValidationError::UnsatisfiedRequirement {
                feature_id,
                missing,
            } => {
                write!(f, "Feature \"{feature_id}\" requires {missing} but no earlier feature produces it")
            }
        }
    }
}

struct FeatureEntry {
    feature: Box<dyn RenderFeature>,
    enabled: bool,
}

/// Ordered list of rendering features. ECS Resource.
pub struct RenderPipeline {
    features: Vec<FeatureEntry>,
}

impl std::fmt::Debug for RenderPipeline {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RenderPipeline")
            .field("feature_count", &self.features.len())
            .finish()
    }
}

impl Resource for RenderPipeline {}

impl RenderPipeline {
    pub fn new() -> Self {
        Self {
            features: Vec::new(),
        }
    }

    /// Append a feature to the end of the list.
    pub fn add_feature(&mut self, feature: Box<dyn RenderFeature>) {
        self.add_feature_enabled(feature, true);
    }

    /// Append a feature with an explicit enabled state.
    pub fn add_feature_enabled(&mut self, feature: Box<dyn RenderFeature>, enabled: bool) {
        self.features.push(FeatureEntry { feature, enabled });
    }

    /// Consume the pipeline, yielding every feature with its enabled
    /// state in registration order. Lets config application carry
    /// plugin-registered features over into a freshly built pipeline.
    pub fn into_features(self) -> Vec<(Box<dyn RenderFeature>, bool)> {
        self.features
            .into_iter()
            .map(|entry| (entry.feature, entry.enabled))
            .collect()
    }

    /// Insert a feature at a specific position.
    pub fn insert_feature(&mut self, index: usize, feature: Box<dyn RenderFeature>) {
        self.features.insert(
            index,
            FeatureEntry {
                feature,
                enabled: true,
            },
        );
    }

    /// Remove a feature by its stable ID. Returns true if found and removed.
    pub fn remove_feature(&mut self, id: &str) -> bool {
        if let Some(pos) = self.features.iter().position(|e| e.feature.id() == id) {
            self.features.remove(pos);
            true
        } else {
            false
        }
    }

    /// Remove a feature by its stable ID and hand back its boxed instance.
    /// Unlike [`Self::remove_feature`], this returns the feature so a caller can
    /// reinsert the exact same instance elsewhere (preserving state the type
    /// carries) instead of reconstructing it. Returns `None` when absent.
    pub fn take_feature(&mut self, id: &str) -> Option<Box<dyn RenderFeature>> {
        let pos = self.features.iter().position(|e| e.feature.id() == id)?;
        Some(self.features.remove(pos).feature)
    }

    /// Toggle a feature on or off at runtime without removing it.
    /// Returns true when a matching feature was found.
    pub fn set_feature_enabled(&mut self, id: &str, enabled: bool) -> bool {
        if let Some(entry) = self.features.iter_mut().find(|e| e.feature.id() == id) {
            entry.enabled = enabled;
            true
        } else {
            false
        }
    }

    /// Move a feature from one position to another (editor drag-and-drop).
    pub fn move_feature(&mut self, from: usize, to: usize) {
        if from >= self.features.len() || to >= self.features.len() || from == to {
            return;
        }
        let entry = self.features.remove(from);
        self.features.insert(to, entry);
    }

    /// Check feature dependencies against the standard imported frame target
    /// and the outputs of earlier features.
    pub fn validate(&self) -> Result<(), Vec<PipelineValidationError>> {
        self.validate_for_output(crate::FRAME_TARGET_GRAPH_OUTPUT)
    }

    /// Validate against the actual color target imported by the frame driver.
    pub fn validate_for_output(&self, output: &str) -> Result<(), Vec<PipelineValidationError>> {
        let mut seen_ids: Vec<&'static str> = Vec::new();
        let mut available = vec![
            PipelineSlot::Buffer("light_buffer".into()),
            PipelineSlot::Color(output.into()),
        ];
        let mut errors = Vec::new();

        for entry in &self.features {
            let feature_id = entry.feature.id();
            if feature_id.is_empty() {
                errors.push(PipelineValidationError::EmptyFeatureId);
            } else if seen_ids.contains(&feature_id) {
                errors.push(PipelineValidationError::DuplicateFeatureId { feature_id });
            } else {
                seen_ids.push(feature_id);
            }

            if !entry.enabled || !entry.feature.is_active() {
                continue;
            }

            for req in entry.feature.requires() {
                if !available.contains(&req) {
                    errors.push(PipelineValidationError::UnsatisfiedRequirement {
                        feature_id,
                        missing: req,
                    });
                }
            }

            available.extend(entry.feature.produces());
        }

        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }

    /// Iterate active features and call build() on each.
    pub fn build_graph(&self, graph: &mut RenderGraph, world: &World) {
        for entry in &self.features {
            if entry.enabled && entry.feature.is_active() {
                entry.feature.build(graph, world);
            }
        }
    }

    /// Returns read-only metadata about all features for the editor UI.
    pub fn feature_info(&self) -> Vec<FeatureInfo> {
        self.features
            .iter()
            .map(|entry| FeatureInfo {
                id: entry.feature.id(),
                name: entry.feature.name().to_string(),
                description: entry.feature.description().to_string(),
                enabled: entry.enabled,
                requires: entry.feature.requires(),
                produces: entry.feature.produces(),
            })
            .collect()
    }

    pub fn has_feature(&self, id: &str) -> bool {
        self.features.iter().any(|entry| entry.feature.id() == id)
    }

    pub fn feature_index(&self, id: &str) -> Option<usize> {
        self.features
            .iter()
            .position(|entry| entry.feature.id() == id)
    }

    /// Number of features in the pipeline.
    pub fn feature_count(&self) -> usize {
        self.features.len()
    }
}

impl Default for RenderPipeline {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
#[path = "tests/pipeline/mod.rs"]
mod tests;
