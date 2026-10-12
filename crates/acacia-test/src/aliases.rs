use std::collections::{BTreeMap, BTreeSet};

use uuid::Uuid;

pub fn fixture_aliases(nodes: impl IntoIterator<Item = (Uuid, String)>) -> BTreeMap<String, Uuid> {
    let mut names = BTreeMap::new();
    let mut ids = BTreeMap::new();
    let mut ambiguous = BTreeSet::new();
    for (id, name) in nodes {
        ids.insert(id.to_string(), id);
        if names.insert(name.clone(), id).is_some() {
            ambiguous.insert(name);
        }
    }
    for name in ambiguous {
        names.remove(&name);
    }
    // Stable identifiers remain addressable even when names collide with them.
    names.extend(ids);
    names
}

#[cfg(test)]
#[path = "tests/aliases/mod.rs"]
mod tests;
