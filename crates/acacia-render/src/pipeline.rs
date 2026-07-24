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

    /// Check that every feature's requires() slots are satisfied by earlier
    /// features' produces() slots.
    pub fn validate(&self) -> Result<(), Vec<PipelineValidationError>> {
        let mut seen_ids: Vec<&'static str> = Vec::new();
        let mut available: Vec<PipelineSlot> = vec![PipelineSlot::Buffer("light_buffer".into())];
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
mod tests {
    use super::*;

    struct TestFeature {
        id: &'static str,
        requires: Vec<PipelineSlot>,
        produces: Vec<PipelineSlot>,
        active: bool,
    }

    impl RenderFeature for TestFeature {
        fn id(&self) -> &'static str {
            self.id
        }
        fn name(&self) -> &str {
            self.id
        }
        fn requires(&self) -> Vec<PipelineSlot> {
            self.requires.clone()
        }
        fn produces(&self) -> Vec<PipelineSlot> {
            self.produces.clone()
        }
        fn build(&self, _graph: &mut RenderGraph, _world: &World) {}
        fn is_active(&self) -> bool {
            self.active
        }
    }

    fn test_feature(
        id: &'static str,
        requires: Vec<PipelineSlot>,
        produces: Vec<PipelineSlot>,
    ) -> Box<dyn RenderFeature> {
        Box::new(TestFeature {
            id,
            requires,
            produces,
            active: true,
        })
    }

    #[test]
    fn empty_pipeline_validates() {
        let pipeline = RenderPipeline::new();
        assert!(pipeline.validate().is_ok());
    }

    #[test]
    fn valid_pipeline_validates() {
        let mut pipeline = RenderPipeline::new();
        pipeline.add_feature(test_feature(
            "opaque",
            vec![],
            vec![
                PipelineSlot::Color("hdr".into()),
                PipelineSlot::Depth("depth".into()),
            ],
        ));
        pipeline.add_feature(test_feature(
            "tonemap",
            vec![PipelineSlot::Color("hdr".into())],
            vec![PipelineSlot::Color("ldr".into())],
        ));
        pipeline.add_feature(test_feature(
            "composite",
            vec![PipelineSlot::Color("ldr".into())],
            vec![],
        ));
        assert!(pipeline.validate().is_ok());
    }

    #[test]
    fn unsatisfied_requirement_fails_validation() {
        let mut pipeline = RenderPipeline::new();
        pipeline.add_feature(test_feature(
            "tonemap",
            vec![PipelineSlot::Color("hdr".into())],
            vec![PipelineSlot::Color("ldr".into())],
        ));
        let errors = pipeline.validate().unwrap_err();
        assert_eq!(errors.len(), 1);
        match &errors[0] {
            PipelineValidationError::UnsatisfiedRequirement {
                feature_id,
                missing,
            } => {
                assert_eq!(*feature_id, "tonemap");
                assert_eq!(*missing, PipelineSlot::Color("hdr".into()));
            }
            other => panic!("unexpected validation error: {other:?}"),
        }
    }

    #[test]
    fn external_light_buffer_is_available_to_pipeline_validation() {
        let mut pipeline = RenderPipeline::new();
        pipeline.add_feature(test_feature(
            "lighting",
            vec![PipelineSlot::Buffer("light_buffer".into())],
            vec![PipelineSlot::Color("hdr".into())],
        ));

        assert!(pipeline.validate().is_ok());
    }

    #[test]
    fn duplicate_feature_id_fails_validation() {
        let mut pipeline = RenderPipeline::new();
        pipeline.add_feature(test_feature("opaque", vec![], vec![]));
        pipeline.add_feature(test_feature("opaque", vec![], vec![]));

        let errors = pipeline.validate().unwrap_err();

        assert!(errors.iter().any(|error| matches!(
            error,
            PipelineValidationError::DuplicateFeatureId {
                feature_id
            } if *feature_id == "opaque"
        )));
    }

    #[test]
    fn disabled_feature_skipped_in_validation() {
        let mut pipeline = RenderPipeline::new();
        pipeline.add_feature(test_feature(
            "tonemap",
            vec![PipelineSlot::Color("hdr".into())],
            vec![PipelineSlot::Color("ldr".into())],
        ));
        pipeline.set_feature_enabled("tonemap", false);
        assert!(pipeline.validate().is_ok());
    }

    #[test]
    fn inactive_feature_skipped_in_validation() {
        let mut pipeline = RenderPipeline::new();
        pipeline.add_feature(Box::new(TestFeature {
            id: "tonemap",
            requires: vec![PipelineSlot::Color("hdr".into())],
            produces: vec![PipelineSlot::Color("ldr".into())],
            active: false,
        }));
        assert!(pipeline.validate().is_ok());
    }

    #[test]
    fn remove_feature_works() {
        let mut pipeline = RenderPipeline::new();
        pipeline.add_feature(test_feature("a", vec![], vec![]));
        pipeline.add_feature(test_feature("b", vec![], vec![]));
        assert_eq!(pipeline.feature_count(), 2);
        assert!(pipeline.remove_feature("a"));
        assert_eq!(pipeline.feature_count(), 1);
        assert!(!pipeline.remove_feature("a"));
    }

    #[test]
    fn take_feature_returns_removed_instance() {
        let mut pipeline = RenderPipeline::new();
        pipeline.add_feature(test_feature("a", vec![], vec![]));
        pipeline.add_feature(test_feature("b", vec![], vec![]));

        let taken = pipeline.take_feature("a").expect("feature a present");
        assert_eq!(taken.id(), "a");
        assert_eq!(pipeline.feature_count(), 1);
        assert!(!pipeline.has_feature("a"));
        assert!(pipeline.take_feature("a").is_none());

        // The handed-back instance can be reinserted without reconstruction.
        pipeline.insert_feature(0, taken);
        assert_eq!(pipeline.feature_count(), 2);
        assert!(pipeline.has_feature("a"));
    }

    #[test]
    fn insert_feature_at_position() {
        let mut pipeline = RenderPipeline::new();
        pipeline.add_feature(test_feature("a", vec![], vec![]));
        pipeline.add_feature(test_feature("c", vec![], vec![]));
        pipeline.insert_feature(1, test_feature("b", vec![], vec![]));

        let info = pipeline.feature_info();
        assert_eq!(info[0].id, "a");
        assert_eq!(info[1].id, "b");
        assert_eq!(info[2].id, "c");
    }

    #[test]
    fn build_graph_calls_active_features() {
        use std::sync::atomic::{AtomicU32, Ordering};
        use std::sync::Arc;

        let counter = Arc::new(AtomicU32::new(0));

        struct CountingFeature(Arc<AtomicU32>);
        impl RenderFeature for CountingFeature {
            fn id(&self) -> &'static str {
                "counter"
            }
            fn name(&self) -> &str {
                "counter"
            }
            fn build(&self, _graph: &mut RenderGraph, _world: &World) {
                self.0.fetch_add(1, Ordering::SeqCst);
            }
        }

        let mut pipeline = RenderPipeline::new();
        pipeline.add_feature(Box::new(CountingFeature(counter.clone())));
        pipeline.add_feature(Box::new(CountingFeature(counter.clone())));

        let mut graph = RenderGraph::new(1920, 1080);
        let world = World::new();
        pipeline.build_graph(&mut graph, &world);

        assert_eq!(counter.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn build_graph_skips_disabled_features() {
        use std::sync::atomic::{AtomicU32, Ordering};
        use std::sync::Arc;

        let counter = Arc::new(AtomicU32::new(0));

        struct CountingFeature {
            id: &'static str,
            counter: Arc<AtomicU32>,
        }
        impl RenderFeature for CountingFeature {
            fn id(&self) -> &'static str {
                self.id
            }
            fn name(&self) -> &str {
                self.id
            }
            fn build(&self, _graph: &mut RenderGraph, _world: &World) {
                self.counter.fetch_add(1, Ordering::SeqCst);
            }
        }

        let mut pipeline = RenderPipeline::new();
        pipeline.add_feature(Box::new(CountingFeature {
            id: "a",
            counter: counter.clone(),
        }));
        pipeline.add_feature(Box::new(CountingFeature {
            id: "b",
            counter: counter.clone(),
        }));
        pipeline.set_feature_enabled("b", false);

        let mut graph = RenderGraph::new(1920, 1080);
        let world = World::new();
        pipeline.build_graph(&mut graph, &world);

        assert_eq!(counter.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn feature_info_reflects_state() {
        let mut pipeline = RenderPipeline::new();
        pipeline.add_feature(test_feature(
            "opaque",
            vec![],
            vec![PipelineSlot::Color("hdr".into())],
        ));
        pipeline.set_feature_enabled("opaque", false);

        let info = pipeline.feature_info();
        assert_eq!(info.len(), 1);
        assert_eq!(info[0].id, "opaque");
        assert!(!info[0].enabled);
    }

    #[test]
    fn feature_id_helpers_do_not_require_full_metadata() {
        let mut pipeline = RenderPipeline::new();
        pipeline.add_feature(test_feature("a", vec![], vec![]));
        pipeline.add_feature(test_feature("b", vec![], vec![]));

        assert!(pipeline.has_feature("a"));
        assert_eq!(pipeline.feature_index("b"), Some(1));
        assert!(!pipeline.has_feature("missing"));
        assert_eq!(pipeline.feature_index("missing"), None);
    }

    #[test]
    fn move_feature_reorders() {
        let mut pipeline = RenderPipeline::new();
        pipeline.add_feature(test_feature("a", vec![], vec![]));
        pipeline.add_feature(test_feature("b", vec![], vec![]));
        pipeline.add_feature(test_feature("c", vec![], vec![]));
        pipeline.move_feature(0, 2);
        let info = pipeline.feature_info();
        assert_eq!(info[0].id, "b");
        assert_eq!(info[1].id, "c");
        assert_eq!(info[2].id, "a");
    }

    #[test]
    fn move_feature_out_of_bounds_is_noop() {
        let mut pipeline = RenderPipeline::new();
        pipeline.add_feature(test_feature("a", vec![], vec![]));
        pipeline.move_feature(0, 5);
        assert_eq!(pipeline.feature_count(), 1);
    }

    #[test]
    fn move_feature_same_position_is_noop() {
        let mut pipeline = RenderPipeline::new();
        pipeline.add_feature(test_feature("a", vec![], vec![]));
        pipeline.add_feature(test_feature("b", vec![], vec![]));
        pipeline.move_feature(1, 1);
        let info = pipeline.feature_info();
        assert_eq!(info[0].id, "a");
        assert_eq!(info[1].id, "b");
    }
}
