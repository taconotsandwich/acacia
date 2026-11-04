use std::collections::{BTreeMap, BTreeSet};

use acacia_asset::{AssetKey, AssetRegistry, ImportManifest, ImportRecord};

/// Where a record's source lives now. A move rekeys the registry and leaves the
/// record under the key it was imported at until the source imports again.
pub(crate) fn current_source_key(record: &ImportRecord, registry: &AssetRegistry) -> AssetKey {
    let primary = record.action.primary();
    registry
        .lookup(primary.asset_id())
        .map_or_else(|| primary.source_key().clone(), |entry| entry.key().clone())
}

pub(crate) struct PublishedImportGraph {
    dependents: BTreeMap<AssetKey, BTreeSet<AssetKey>>,
    prerequisites: BTreeMap<AssetKey, BTreeSet<AssetKey>>,
    claimed_owners: BTreeMap<AssetKey, BTreeSet<AssetKey>>,
}

impl PublishedImportGraph {
    pub(crate) fn from_manifest(manifest: &ImportManifest, registry: &AssetRegistry) -> Self {
        let mut graph = Self {
            dependents: BTreeMap::new(),
            prerequisites: BTreeMap::new(),
            claimed_owners: BTreeMap::new(),
        };
        for record in manifest.all_records() {
            let consumer = current_source_key(record, registry);
            for input in record.action.source_inputs() {
                if input.source_key() == record.action.primary().source_key() {
                    continue;
                }
                let owners = if input.is_claimed() {
                    &mut graph.claimed_owners
                } else {
                    &mut graph.dependents
                };
                owners
                    .entry(input.source_key().clone())
                    .or_default()
                    .insert(consumer.clone());
            }
            for dependency in record.action.asset_dependencies() {
                let Some(producer_record) = manifest.record_for_output(dependency.asset_id())
                else {
                    continue;
                };
                let producer = current_source_key(producer_record, registry);
                if producer == consumer {
                    continue;
                }
                graph
                    .dependents
                    .entry(producer.clone())
                    .or_default()
                    .insert(consumer.clone());
                graph
                    .prerequisites
                    .entry(consumer.clone())
                    .or_default()
                    .insert(producer);
            }
        }
        graph
    }

    pub(crate) fn owners_for_selected_input(&self, source: &AssetKey) -> BTreeSet<AssetKey> {
        let mut owners = self.dependents.get(source).cloned().unwrap_or_default();
        owners.extend(self.claimed_owners_for_source(source));
        owners
    }

    pub(crate) fn claimed_owners_for_source(&self, source: &AssetKey) -> BTreeSet<AssetKey> {
        self.claimed_owners.get(source).cloned().unwrap_or_default()
    }

    pub(crate) fn retain_dependents(&self, retained: &mut BTreeSet<AssetKey>) {
        retain_transitive(&self.dependents, retained);
    }

    pub(crate) fn retain_prerequisites(&self, retained: &mut BTreeSet<AssetKey>) {
        retain_transitive(&self.prerequisites, retained);
    }

    pub(crate) fn dependency_index(&self) -> BTreeMap<String, Vec<String>> {
        let sources = self
            .dependents
            .keys()
            .chain(self.claimed_owners.keys())
            .cloned()
            .collect::<BTreeSet<_>>();
        sources
            .into_iter()
            .filter_map(|source| {
                let owners = self.owners_for_selected_input(&source);
                (!owners.is_empty()).then(|| {
                    (
                        source.path_without_scheme().to_string(),
                        owners
                            .into_iter()
                            .map(|owner| owner.path_without_scheme().to_string())
                            .collect(),
                    )
                })
            })
            .collect()
    }
}

fn retain_transitive(
    graph: &BTreeMap<AssetKey, BTreeSet<AssetKey>>,
    retained: &mut BTreeSet<AssetKey>,
) {
    let mut frontier = retained.iter().cloned().collect::<Vec<_>>();
    while let Some(source) = frontier.pop() {
        let Some(related) = graph.get(&source) else {
            continue;
        };
        for related in related {
            if retained.insert(related.clone()) {
                frontier.push(related.clone());
            }
        }
    }
}
