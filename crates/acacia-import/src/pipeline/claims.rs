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
mod tests {
    use super::*;

    fn source(path: &str) -> AssetKey {
        AssetKey::project(path).unwrap()
    }

    #[test]
    fn suppressed_claims_do_not_suppress_their_targets() {
        let sources = [source("a"), source("b"), source("c")];
        let claims = [vec![source("b")], vec![source("c")], Vec::new()];

        assert_eq!(
            retained_claim_roots(
                &sources,
                &claims,
                Path::new("/project"),
                &ImportTarget::default()
            )
            .unwrap(),
            vec![true, false, true]
        );
    }

    #[test]
    fn retained_owner_can_suppress_an_otherwise_cyclic_group() {
        let sources = [source("owner"), source("a"), source("b")];
        let claims = [
            vec![source("a"), source("b")],
            vec![source("b")],
            vec![source("a")],
        ];

        assert_eq!(
            retained_claim_roots(
                &sources,
                &claims,
                Path::new("/project"),
                &ImportTarget::default()
            )
            .unwrap(),
            vec![true, false, false]
        );
    }

    #[test]
    fn unresolved_claim_cycles_and_ambiguous_owners_are_rejected() {
        let cyclic_sources = [source("a"), source("b")];
        let cyclic_claims = [vec![source("b")], vec![source("a")]];
        assert!(retained_claim_roots(
            &cyclic_sources,
            &cyclic_claims,
            Path::new("/project"),
            &ImportTarget::default()
        )
        .is_err());

        let ambiguous_sources = [source("a"), source("b"), source("claimed")];
        let ambiguous_claims = [vec![source("claimed")], vec![source("claimed")], Vec::new()];
        assert!(retained_claim_roots(
            &ambiguous_sources,
            &ambiguous_claims,
            Path::new("/project"),
            &ImportTarget::default()
        )
        .is_err());
    }
}
