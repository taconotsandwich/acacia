//! The registered routes closest to a name the registry does not know, so a
//! caller holding an old or mistyped route name is told what to call instead.

use super::{route_spec, route_specs};

/// Most routes suggested for one unknown name.
const MAX_SUGGESTIONS: usize = 3;

/// Registered routes closest to `api`, best first: those ending in the same
/// operation, so a route that moved to another namespace is found, then those
/// within a few edits of it. Empty when nothing is close; `api` itself is
/// never suggested.
pub fn similar_routes(api: &str) -> Vec<&'static str> {
    let wanted = api.to_ascii_lowercase();
    let wanted_operation = operation(&wanted);
    let budget = (wanted.len() / 4).max(3);
    let mut scored: Vec<(bool, usize, &'static str)> = route_specs()
        .filter(|spec| spec.api != api)
        .filter_map(|spec| {
            let candidate = spec.api.to_ascii_lowercase();
            let same_operation =
                !wanted_operation.is_empty() && operation(&candidate) == wanted_operation;
            let distance = edit_distance(&wanted, &candidate);
            (same_operation || distance <= budget).then_some((!same_operation, distance, spec.api))
        })
        .collect();
    scored.sort_unstable();
    scored
        .into_iter()
        .take(MAX_SUGGESTIONS)
        .map(|(_, _, api)| api)
        .collect()
}

/// A sentence naming the closest routes, to append to an error about `api`;
/// empty when `api` is registered or nothing is close to it.
pub fn closest_routes_hint(api: &str) -> String {
    if route_spec(api).is_some() {
        return String::new();
    }
    let similar = similar_routes(api);
    if similar.is_empty() {
        return String::new();
    }
    format!(" Closest routes: {}.", similar.join(", "))
}

/// The last dotted segment of a route name: what the route does.
fn operation(api: &str) -> &str {
    api.rsplit('.').next().unwrap_or(api)
}

/// Levenshtein distance over bytes; route names are ASCII.
fn edit_distance(left: &str, right: &str) -> usize {
    let (left, right) = (left.as_bytes(), right.as_bytes());
    let mut previous: Vec<usize> = (0..=right.len()).collect();
    let mut current = vec![0; right.len() + 1];
    for (row, &l) in left.iter().enumerate() {
        current[0] = row + 1;
        for (column, &r) in right.iter().enumerate() {
            let substitution = previous[column] + usize::from(l != r);
            current[column + 1] = substitution
                .min(previous[column + 1] + 1)
                .min(current[column] + 1);
        }
        std::mem::swap(&mut previous, &mut current);
    }
    previous[right.len()]
}
