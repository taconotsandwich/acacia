use std::collections::{BTreeMap, BTreeSet};

use acacia_import_protocol::ImportFailure;

use super::ImportPipeline;

impl ImportPipeline {
    pub(crate) fn dependency_index(
        &mut self,
    ) -> Result<BTreeMap<String, Vec<String>>, ImportFailure> {
        let baseline_registry = self.registry.clone();
        let baseline_manifest = self.manifest.clone();
        let result = (|| {
            let plan = self.plan_import_batch()?;
            let (actions, graph) = plan.into_schedule_parts();
            let mut index = BTreeMap::<String, BTreeSet<String>>::new();

            for action in actions.iter().flatten() {
                let owner = action.source_key().path_without_scheme().to_string();
                for input in action.planning_action.source_inputs() {
                    let source = input.source_key().path_without_scheme();
                    if source != owner {
                        index
                            .entry(source.to_string())
                            .or_default()
                            .insert(owner.clone());
                    }
                }
            }

            for producer in 0..graph.len() {
                let Some(producer_action) = actions[producer].as_ref() else {
                    continue;
                };
                let producer_source = producer_action.source_key().path_without_scheme();
                for &consumer in graph.dependents(producer) {
                    let consumer_source = actions[consumer]
                        .as_ref()
                        .expect("planned dependency target exists")
                        .source_key()
                        .path_without_scheme();
                    index
                        .entry(producer_source.to_string())
                        .or_default()
                        .insert(consumer_source.to_string());
                }
            }

            Ok(index
                .into_iter()
                .map(|(source, dependents)| (source, dependents.into_iter().collect()))
                .collect())
        })();
        self.registry = baseline_registry;
        self.manifest = baseline_manifest;
        result
    }
}
