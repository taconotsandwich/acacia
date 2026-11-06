use std::cmp::Ordering;

use serde::{Deserialize, Serialize};

use super::{ComponentEditorDeclaration, DeclarationError, FieldDrawerDeclaration};

/// Where a component editor or field drawer comes from. For one target, a
/// project's replaces a package's, which replaces the engine's; two at the
/// winning level conflict.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DeclarationLevel {
    /// The editor itself.
    Engine,
    /// An engine package's editor code.
    Package,
    /// The open project's editor code.
    Project,
}

/// A declaration chosen per target by level rather than unique by name.
pub(super) trait LevelledDeclaration: Clone {
    const KIND: &'static str;
    fn target(&self) -> &str;
    fn level(&self) -> DeclarationLevel;
}

impl LevelledDeclaration for ComponentEditorDeclaration {
    const KIND: &'static str = "component editor";
    fn target(&self) -> &str {
        &self.component_type
    }
    fn level(&self) -> DeclarationLevel {
        self.level
    }
}

impl LevelledDeclaration for FieldDrawerDeclaration {
    const KIND: &'static str = "field drawer";
    fn target(&self) -> &str {
        &self.attribute
    }
    fn level(&self) -> DeclarationLevel {
        self.level
    }
}

/// Compose `other`'s declarations after `current`'s: an entry of a higher
/// level replaces the one it targets in place, a lower one is dropped, and one
/// at the same level conflicts.
pub(super) fn merged<T: LevelledDeclaration>(
    current: &[T],
    other: Vec<T>,
    producer: &str,
    other_producer: &str,
) -> Result<Vec<T>, DeclarationError> {
    let mut merged = current.to_vec();
    for entry in other {
        let Some(index) = merged
            .iter()
            .position(|kept| kept.target() == entry.target())
        else {
            merged.push(entry);
            continue;
        };
        match entry.level().cmp(&merged[index].level()) {
            Ordering::Greater => merged[index] = entry,
            Ordering::Less => {}
            Ordering::Equal => {
                return Err(DeclarationError::DuplicateIdentity {
                    kind: T::KIND,
                    id: entry.target().to_owned(),
                    first_producer: producer.to_owned(),
                    second_producer: other_producer.to_owned(),
                });
            }
        }
    }
    Ok(merged)
}
