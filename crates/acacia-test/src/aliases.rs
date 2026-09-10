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
mod tests {
    use super::*;

    fn id(value: u128) -> Uuid {
        Uuid::from_u128(value)
    }

    #[test]
    fn unique_names_and_identifiers_resolve_the_same_nodes() {
        let aliases = fixture_aliases([(id(1), "Player".into()), (id(2), "Camera".into())]);
        assert_eq!(aliases.len(), 4);
        assert_eq!(aliases["Player"], id(1));
        assert_eq!(aliases[&id(1).to_string()], id(1));
        assert_eq!(aliases["Camera"], id(2));
        assert_eq!(aliases[&id(2).to_string()], id(2));
    }

    #[test]
    fn ambiguous_names_are_removed_without_losing_identifiers() {
        let nodes = [
            (id(1), "duplicate".into()),
            (id(2), "duplicate".into()),
            (id(3), "unique".into()),
        ];
        let aliases = fixture_aliases(nodes.clone());
        assert!(!aliases.contains_key("duplicate"));
        assert_eq!(aliases["unique"], id(3));
        for (id, _) in &nodes {
            assert_eq!(aliases[&id.to_string()], *id);
        }
        assert_eq!(aliases, fixture_aliases(nodes.into_iter().rev()));
    }

    #[test]
    fn a_name_cannot_shadow_a_different_nodes_identifier_in_either_order() {
        let nodes = [(id(1), "Player".into()), (id(2), id(1).to_string())];
        let aliases = fixture_aliases(nodes.clone());
        assert_eq!(aliases["Player"], id(1));
        assert_eq!(aliases[&id(1).to_string()], id(1));
        assert_eq!(aliases[&id(2).to_string()], id(2));
        assert_eq!(aliases, fixture_aliases(nodes.into_iter().rev()));
    }

    #[test]
    fn ambiguous_identifier_names_still_leave_the_real_identifier_available() {
        let nodes = [
            (id(1), "Player".into()),
            (id(2), id(1).to_string()),
            (id(3), id(1).to_string()),
        ];
        let aliases = fixture_aliases(nodes.clone());
        assert_eq!(aliases[&id(1).to_string()], id(1));
        assert_eq!(aliases[&id(2).to_string()], id(2));
        assert_eq!(aliases[&id(3).to_string()], id(3));
        assert_eq!(aliases, fixture_aliases(nodes.into_iter().rev()));
    }

    #[test]
    fn self_named_identifiers_and_empty_fixtures_are_valid() {
        let aliases = fixture_aliases([(id(1), id(1).to_string())]);
        assert_eq!(aliases.len(), 1);
        assert_eq!(aliases[&id(1).to_string()], id(1));
        assert!(fixture_aliases([]).is_empty());
    }
}
