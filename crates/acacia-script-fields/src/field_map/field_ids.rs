use std::cmp::Ordering;
use std::collections::HashMap;
use std::fmt;

use super::types::{DynamicFieldEntry, FieldBlobEntry, FieldEntry};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum FieldStorage {
    Fixed,
    Dynamic,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FieldIdAssignment {
    pub id: u32,
    pub storage: FieldStorage,
    pub canonical_name: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DeterministicFieldIds {
    assignments: Vec<FieldIdAssignment>,
    names: HashMap<String, u32>,
}

impl DeterministicFieldIds {
    pub fn from_blob(entry: &FieldBlobEntry) -> Result<Self, FieldIdError> {
        Self::new(&entry.fields, &entry.dynamic_fields)
    }

    pub fn new(fixed_fields: &[FieldEntry], dynamic_fields: &[DynamicFieldEntry]) -> Result<Self, FieldIdError> {
        let total = fixed_fields
            .len()
            .checked_add(dynamic_fields.len())
            .ok_or(FieldIdError::TooManyFields)?;
        if total > u32::MAX as usize {
            return Err(FieldIdError::TooManyFields);
        }

        let mut fixed = fixed_fields.iter().collect::<Vec<_>>();
        fixed.sort_by(|left, right| {
            left.ecs_offset
                .cmp(&right.ecs_offset)
                .then_with(|| compare_utf16_ordinal(&left.name, &right.name))
                .then_with(|| left.type_tag.cmp(&right.type_tag))
        });
        for pair in fixed.windows(2) {
            if pair[0].ecs_offset == pair[1].ecs_offset
                && pair[0].name == pair[1].name
                && pair[0].type_tag == pair[1].type_tag
            {
                return Err(FieldIdError::DuplicateFixedLeaf {
                    ecs_offset: pair[0].ecs_offset,
                    name: pair[0].name.clone(),
                    type_tag: pair[0].type_tag,
                });
            }
        }

        let mut dynamic = dynamic_fields.iter().collect::<Vec<_>>();
        dynamic.sort_by(|left, right| compare_utf16_ordinal(&left.name, &right.name));

        let mut pending = Vec::with_capacity(total);
        pending.extend(
            fixed
                .into_iter()
                .map(|field| (FieldStorage::Fixed, field.name.as_str())),
        );
        pending.extend(
            dynamic
                .into_iter()
                .map(|field| (FieldStorage::Dynamic, field.name.as_str())),
        );

        let mut canonical_names = HashMap::with_capacity(total);
        for (index, (_, name)) in pending.iter().enumerate() {
            validate_field_name(name)?;
            let id = u32::try_from(index + 1).map_err(|_| FieldIdError::TooManyFields)?;
            if let Some(previous_id) = canonical_names.insert((*name).to_owned(), id) {
                return Err(FieldIdError::DuplicateCanonicalName {
                    name: (*name).to_owned(),
                    first_id: previous_id,
                    second_id: id,
                });
            }
        }

        let mut assignments = Vec::with_capacity(total);
        for (index, (storage, canonical_name)) in pending.into_iter().enumerate() {
            let id = u32::try_from(index + 1).map_err(|_| FieldIdError::TooManyFields)?;
            assignments.push(FieldIdAssignment {
                id,
                storage,
                canonical_name: canonical_name.to_owned(),
            });
        }

        Ok(Self {
            assignments,
            names: canonical_names,
        })
    }

    pub fn id_for_name(&self, name: &str) -> Option<u32> {
        self.names.get(name).copied()
    }

    pub fn assignments(&self) -> &[FieldIdAssignment] {
        &self.assignments
    }

    pub fn len(&self) -> usize {
        self.assignments.len()
    }

    pub fn is_empty(&self) -> bool {
        self.assignments.is_empty()
    }
}

fn compare_utf16_ordinal(left: &str, right: &str) -> Ordering {
    left.encode_utf16().cmp(right.encode_utf16())
}

fn validate_field_name(name: &str) -> Result<(), FieldIdError> {
    if name.is_empty() {
        return Err(FieldIdError::EmptyName);
    }
    Ok(())
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum FieldIdError {
    TooManyFields,
    EmptyName,
    DuplicateFixedLeaf {
        ecs_offset: u16,
        name: String,
        type_tag: u8,
    },
    DuplicateCanonicalName {
        name: String,
        first_id: u32,
        second_id: u32,
    },
}

impl fmt::Display for FieldIdError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooManyFields => formatter.write_str("field ID space is exhausted"),
            Self::EmptyName => formatter.write_str("field has an empty canonical name"),
            Self::DuplicateFixedLeaf {
                ecs_offset,
                name,
                type_tag,
            } => write!(
                formatter,
                "duplicate fixed field leaf {name} at offset {ecs_offset} with tag {type_tag}"
            ),
            Self::DuplicateCanonicalName {
                name,
                first_id,
                second_id,
            } => write!(
                formatter,
                "canonical field name {name} is assigned to both IDs {first_id} and {second_id}"
            ),
        }
    }
}

impl std::error::Error for FieldIdError {}

#[cfg(test)]
#[path = "../tests/field_map/field_ids.rs"]
mod tests;
