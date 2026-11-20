use super::*;

struct RecordChange {
    target: ImportTarget,
    source: crate::AssetKey,
    before: Option<crate::ImportRecord>,
    after: Option<crate::ImportRecord>,
}

impl ProjectImportStore {
    /// Carry independent imports through undo/redo snapshots without moving HEAD.
    /// Overlapping edits, ownership collisions and changed dependencies are refused.
    pub fn rebase_independent_history(
        project_root: &Path,
        before: &Sha256Digest,
        current: &Sha256Digest,
        generations: &BTreeSet<Sha256Digest>,
        protected_sources: &BTreeSet<crate::AssetKey>,
    ) -> Result<Option<BTreeMap<Sha256Digest, Sha256Digest>>, AssetRegistryError> {
        let mut write = Self::begin_write(project_root)?;
        if write.base_generation_sha256() != Some(current) {
            return Ok(None);
        }
        let baseline = write.open_generation(before)?;
        let live = write.open_generation(current)?;
        if baseline
            .manifests
            .keys()
            .any(|key| !live.manifests.contains_key(key))
        {
            return Ok(None);
        }
        let mut changes = Vec::new();
        for (key, manifest) in &live.manifests {
            let old = baseline.manifests.get(key);
            let sources: BTreeSet<_> = manifest
                .all_records()
                .chain(old.into_iter().flat_map(|m| m.all_records()))
                .map(|record| record.action.primary().source_key().clone())
                .collect();
            for source in sources {
                let before = old.and_then(|m| m.get(&source));
                let after = manifest.get(&source);
                if before != after {
                    changes.push(RecordChange {
                        target: manifest.target().clone(),
                        source,
                        before: before.cloned(),
                        after: after.cloned(),
                    });
                }
            }
        }
        if changes
            .iter()
            .filter_map(|change| change.after.as_ref())
            .any(|record| {
                record
                    .action
                    .source_inputs()
                    .iter()
                    .any(|input| protected_sources.contains(input.source_key()))
            })
            || baseline
                .registry
                .all_entries()
                .iter()
                .chain(live.registry.all_entries())
                .any(|entry| {
                    baseline.registry.lookup(entry.id()) != live.registry.lookup(entry.id())
                        && protected_sources.iter().any(|source| {
                            source.path_without_scheme() == entry.key().path_without_scheme()
                        })
                })
        {
            return Ok(None);
        }
        let changed_ids: std::collections::HashSet<_> = changes
            .iter()
            .flat_map(|change| change.before.iter().chain(&change.after))
            .flat_map(|record| record.outputs.iter().map(|output| output.asset_id))
            .collect();
        let mut snapshots = Vec::new();
        for generation in generations {
            if generation == before {
                snapshots.push((
                    generation.clone(),
                    live.registry.clone(),
                    live.manifests.clone(),
                ));
                continue;
            }
            let snapshot = write.open_generation(generation)?;
            let Some(registry) = snapshot
                .registry
                .apply_independent_changes(&baseline.registry, &live.registry)
            else {
                return Ok(None);
            };
            if changed_ids.iter().any(|id| {
                baseline
                    .manifests
                    .keys()
                    .chain(snapshot.manifests.keys())
                    .any(|key| {
                        baseline
                            .manifests
                            .get(key)
                            .and_then(|m| m.record_for_output(*id))
                            != snapshot
                                .manifests
                                .get(key)
                                .and_then(|m| m.record_for_output(*id))
                    })
            }) {
                return Ok(None);
            }
            for record in changes.iter().filter_map(|change| change.after.as_ref()) {
                for input in record.action.source_inputs() {
                    let before_inputs: BTreeSet<_> = baseline
                        .manifests
                        .values()
                        .flat_map(|m| m.all_records())
                        .flat_map(|r| r.action.source_inputs())
                        .filter(|i| i.source_key() == input.source_key())
                        .map(|i| i.content_sha256())
                        .collect();
                    let historical_inputs: BTreeSet<_> = snapshot
                        .manifests
                        .values()
                        .flat_map(|m| m.all_records())
                        .flat_map(|r| r.action.source_inputs())
                        .filter(|i| i.source_key() == input.source_key())
                        .map(|i| i.content_sha256())
                        .collect();
                    if before_inputs != historical_inputs {
                        return Ok(None);
                    }
                }
            }
            let mut manifests = snapshot.manifests;
            for change in &changes {
                let key = change.target.cache_key();
                if manifests.get(&key).and_then(|m| m.get(&change.source)) != change.before.as_ref()
                {
                    return Ok(None);
                }
                if let Some(record) = &change.after {
                    // A dependant compiled against an edited historical asset
                    // cannot be reused when undo restores a different version.
                    if record
                        .outputs
                        .iter()
                        .flat_map(|output| output.dependencies.iter().copied())
                        .chain(
                            record
                                .action
                                .asset_dependencies()
                                .iter()
                                .map(|dependency| dependency.asset_id()),
                        )
                        .any(|id| {
                            !changed_ids.contains(&id)
                                && manifests.get(&key).and_then(|m| m.record_for_output(id))
                                    != live
                                        .manifests
                                        .get(&key)
                                        .and_then(|m| m.record_for_output(id))
                        })
                    {
                        return Ok(None);
                    }
                }
            }
            for change in &changes {
                let manifest = manifests
                    .entry(change.target.cache_key())
                    .or_insert_with(|| ImportManifest::new(change.target.clone()));
                manifest.remove_source(&change.source);
                if let Some(record) = &change.after {
                    manifest.upsert(record.clone())?;
                }
            }
            for (key, manifest) in &live.manifests {
                manifests
                    .entry(key.clone())
                    .or_insert_with(|| ImportManifest::new(manifest.target().clone()));
            }
            snapshots.push((generation.clone(), registry, manifests));
        }
        // Validate every snapshot before publishing any of them. Publication
        // adds immutable generations; HEAD and the user's source files stay put.
        let mut plans = Vec::new();
        for (original, registry, manifests) in snapshots {
            write.registry = registry;
            write.manifests = manifests;
            plans.push((original, write.generation_plan()?));
        }
        let mut rebased = BTreeMap::new();
        let mut published = generations.clone();
        published.insert(current.clone());
        for (original, plan) in plans {
            if published.insert(plan.generation_sha256.clone()) {
                let staged = write.stage_generation(
                    &plan.generation_sha256,
                    &plan.descriptor,
                    &plan.registry_source,
                    &plan.manifest_sources,
                )?;
                write.publish_generation(&plan.generation_sha256, &staged)?;
            }
            rebased.insert(original, plan.generation_sha256);
        }
        Ok(Some(rebased))
    }
}
