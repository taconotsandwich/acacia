use std::collections::{BTreeSet, HashSet};

use acacia_core::Entity;

use super::CanvasHosts;

/// Refuse every edge in a cycle before placement reads the graph. Authored
/// components stay intact; the resolved canvases fall back to their own windows.
pub(super) fn refuse(
    hosts: &mut CanvasHosts,
    reported: &mut BTreeSet<Vec<Entity>>,
) -> HashSet<Entity> {
    let mut cycles = BTreeSet::new();
    for &entity in hosts.keys() {
        let mut path = Vec::new();
        let mut current = entity;
        loop {
            if let Some(start) = path.iter().position(|&seen| seen == current) {
                let mut cycle = path[start..].to_vec();
                let first = cycle
                    .iter()
                    .enumerate()
                    .min_by_key(|(_, member)| *member)
                    .map(|(index, _)| index)
                    .expect("a cycle has a member");
                cycle.rotate_left(first);
                cycles.insert(cycle);
                break;
            }
            let Some(&(_, Some(host))) = hosts.get(&current) else {
                break;
            };
            path.push(current);
            current = host;
        }
    }

    for cycle in cycles.difference(reported) {
        tracing::error!(
            target: "acacia_ui::mount",
            canvases = ?cycle,
            "refused canvas mount cycle; cyclic canvases remain unmounted"
        );
    }
    let refused: HashSet<Entity> = cycles.iter().flatten().copied().collect();
    *reported = cycles;
    for entity in &refused {
        if let Some((_, host)) = hosts.get_mut(entity) {
            *host = None;
        }
    }
    refused
}
