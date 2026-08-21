use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use acacia_asset::{AssetKey, ImportTarget};
use acacia_import_protocol::ImportFailure;

use super::planning_failure;

pub(super) fn retained_claim_roots(
    sources: &[AssetKey],
    claims: &[Vec<AssetKey>],
    project_root: &Path,
    target: &ImportTarget,
) -> Result<Vec<bool>, ImportFailure> {
    let index_by_source = sources
        .iter()
        .cloned()
        .enumerate()
        .map(|(index, source)| (source, index))
        .collect::<BTreeMap<_, _>>();
    let mut retained = vec![false; sources.len()];
    let mut owners = BTreeMap::<AssetKey, usize>::new();
    let mut active = (0..sources.len()).collect::<BTreeSet<_>>();

    while !active.is_empty() {
        let roots = active
            .iter()
            .copied()
            .filter(|candidate| {
                !active.iter().any(|owner| {
                    claims[*owner]
                        .iter()
                        .any(|source| index_by_source.get(source) == Some(candidate))
                })
            })
            .collect::<Vec<_>>();
        if roots.is_empty() {
            let blocked = active
                .iter()
                .map(|index| sources[*index].to_string())
                .collect::<Vec<_>>();
            return Err(planning_failure(
                project_root,
                target,
                format!(
                    "import source claims are cyclic among [{}]",
                    blocked.join(", ")
                ),
            ));
        }

        let mut suppressed = BTreeSet::new();
        for index in roots {
            retained[index] = true;
            active.remove(&index);
            for claimed in &claims[index] {
                if let Some(first) = owners.insert(claimed.clone(), index) {
                    return Err(planning_failure(
                        project_root,
                        target,
                        format!(
                            "import source `{claimed}` is claimed by retained sources `{}` and `{}`",
                            sources[first], sources[index]
                        ),
                    ));
                }
                if let Some(claimed_index) = index_by_source.get(claimed) {
                    suppressed.insert(*claimed_index);
                }
            }
        }
        for index in suppressed {
            active.remove(&index);
        }
    }

    Ok(retained)
}

#[cfg(test)]
#[path = "../tests/pipeline/claims/mod.rs"]
mod tests;
