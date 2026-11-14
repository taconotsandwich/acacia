//! The rules a reference contract's implementations follow so a data asset's `type` key
//! names exactly one of them, as constant functions the `#[serializable(reference)]` derive
//! asserts while the contract compiles: the managed generator's ACASER002, ACASER003 and
//! ACASER004.

use crate::codec::simple_name;
use crate::references::Implementation;

/// Whether two names are the same text.
pub const fn same_name(left: &str, right: &str) -> bool {
    let (left, right) = (left.as_bytes(), right.as_bytes());
    if left.len() != right.len() {
        return false;
    }
    let mut index = 0;
    while index < left.len() {
        if left[index] != right[index] {
            return false;
        }
        index += 1;
    }
    true
}

/// Whether the implementation at `index` has an old short name that another implementation
/// has as its short name or also had (ACASER003): such a name would name two.
pub const fn former_name_in_use(implementations: &[Implementation], index: usize) -> bool {
    let formers = implementations[index].former_names;
    let mut former = 0;
    while former < formers.len() {
        if short_name_taken(implementations, index, simple_name(formers[former])) {
            return true;
        }
        former += 1;
    }
    false
}

/// Whether an implementation other than the one at `owner` has `name` as its short name or
/// as an old short name.
const fn short_name_taken(implementations: &[Implementation], owner: usize, name: &str) -> bool {
    let mut other = 0;
    while other < implementations.len() {
        if other != owner {
            let implementation = implementations[other];
            if same_name(implementation.simple_name, name) {
                return true;
            }
            let mut former = 0;
            while former < implementation.former_names.len() {
                if same_name(simple_name(implementation.former_names[former]), name) {
                    return true;
                }
                former += 1;
            }
        }
        other += 1;
    }
    false
}

/// Whether `keys` holds `key`.
pub const fn stores_key(keys: &[&str], key: &str) -> bool {
    let mut index = 0;
    while index < keys.len() {
        if same_name(keys[index], key) {
            return true;
        }
        index += 1;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::{former_name_in_use, same_name, stores_key};
    use crate::references::Implementation;

    const fn implementation(
        name: &'static str,
        former_names: &'static [&'static str],
    ) -> Implementation {
        Implementation {
            name,
            simple_name: crate::codec::simple_name(name),
            former_names,
        }
    }

    #[test]
    fn names_compare_as_text() {
        assert!(same_name("Dash", "Dash"));
        assert!(!same_name("Dash", "Dasher"));
        assert!(!same_name("Dash", "dash"));
        assert!(stores_key(&["label", "type"], "type"));
        assert!(!stores_key(&["label"], "type"));
    }

    #[test]
    fn an_old_short_name_names_one_implementation() {
        let distinct = [
            implementation("Game.Dash", &["Old.Blink"]),
            implementation("Game.Chain", &["Old.Link", "Game.Chain"]),
        ];
        assert!(!former_name_in_use(&distinct, 0));
        assert!(!former_name_in_use(&distinct, 1));
        let current = [
            implementation("Game.Dash", &[]),
            implementation("Game.Chain", &["Older.Dash"]),
        ];
        assert!(former_name_in_use(&current, 1));
        let claimed = [
            implementation("Game.Dash", &["Old.Blink"]),
            implementation("Game.Chain", &["Other.Blink"]),
        ];
        assert!(former_name_in_use(&claimed, 0));
        assert!(former_name_in_use(&claimed, 1));
    }
}
