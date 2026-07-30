use std::fmt;

use acacia_storage::{
    PersistenceError, PersistenceFields, PersistenceManager, PersistenceValue, SaveDocument,
};
use acacia_validation::EvidenceDigest;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::scenario) struct LivePersistenceState {
    pub(in crate::scenario) level: String,
    pub(in crate::scenario) score: i64,
    pub(in crate::scenario) health: i64,
    pub(in crate::scenario) inventory: Vec<String>,
}

impl LivePersistenceState {
    pub(in crate::scenario) fn reviewed() -> Self {
        Self {
            level: "forest-temple".to_owned(),
            score: 4_200,
            health: 87,
            inventory: vec![
                "bronze-key".to_owned(),
                "healing-herb".to_owned(),
                "moon-shard".to_owned(),
            ],
        }
    }

    pub(in crate::scenario) fn sentinel() -> Self {
        Self {
            level: "sentinel-level".to_owned(),
            score: -11,
            health: 1,
            inventory: vec!["sentinel-item".to_owned()],
        }
    }

    pub(in crate::scenario) fn fields(&self) -> PersistenceFields {
        PersistenceFields::from([
            ("health".to_owned(), PersistenceValue::Integer(self.health)),
            (
                "inventory".to_owned(),
                PersistenceValue::Array(
                    self.inventory
                        .iter()
                        .cloned()
                        .map(PersistenceValue::String)
                        .collect(),
                ),
            ),
            (
                "level".to_owned(),
                PersistenceValue::String(self.level.clone()),
            ),
            ("score".to_owned(), PersistenceValue::Integer(self.score)),
        ])
    }

    fn from_document(document: SaveDocument) -> Result<Self, ProjectionError> {
        let mut fields = document.data;
        let health = take_integer(&mut fields, "health")?;
        let inventory = take_string_array(&mut fields, "inventory")?;
        let level = take_string(&mut fields, "level")?;
        let score = take_integer(&mut fields, "score")?;
        if !fields.is_empty() {
            return Err(ProjectionError::UnexpectedFields(
                fields.into_keys().collect(),
            ));
        }
        Ok(Self {
            level,
            score,
            health,
            inventory,
        })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::scenario) enum ProjectionError {
    EmptySlot,
    MissingField(&'static str),
    WrongType(&'static str),
    WrongArrayItemType { field: &'static str, index: usize },
    UnexpectedFields(Vec<String>),
}

#[derive(Debug)]
pub(in crate::scenario) enum FixtureLoadError {
    Persistence(PersistenceError),
    Projection(ProjectionError),
}

impl fmt::Display for FixtureLoadError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Persistence(error) => write!(formatter, "persistence error: {error}"),
            Self::Projection(error) => write!(formatter, "projection error: {error:?}"),
        }
    }
}

pub(in crate::scenario) fn apply_slot(
    manager: &PersistenceManager,
    state: &mut LivePersistenceState,
) -> Result<(), FixtureLoadError> {
    let document = manager
        .read_save(0)
        .map_err(FixtureLoadError::Persistence)?
        .ok_or(FixtureLoadError::Projection(ProjectionError::EmptySlot))?;
    let candidate =
        LivePersistenceState::from_document(document).map_err(FixtureLoadError::Projection)?;
    *state = candidate;
    Ok(())
}

pub(in crate::scenario) fn live_projection_digest(state: &LivePersistenceState) -> EvidenceDigest {
    let mut bytes = b"acacia-persistence-live-projection\0v1".to_vec();
    push_string(&mut bytes, &state.level);
    bytes.extend_from_slice(&state.score.to_le_bytes());
    bytes.extend_from_slice(&state.health.to_le_bytes());
    bytes.extend_from_slice(
        &u64::try_from(state.inventory.len())
            .expect("persistence inventory length fits u64")
            .to_le_bytes(),
    );
    for item in &state.inventory {
        push_string(&mut bytes, item);
    }
    EvidenceDigest::from_bytes(&bytes)
}

fn take_integer(
    fields: &mut PersistenceFields,
    name: &'static str,
) -> Result<i64, ProjectionError> {
    match fields.remove(name) {
        Some(PersistenceValue::Integer(value)) => Ok(value),
        Some(_) => Err(ProjectionError::WrongType(name)),
        None => Err(ProjectionError::MissingField(name)),
    }
}

fn take_string(
    fields: &mut PersistenceFields,
    name: &'static str,
) -> Result<String, ProjectionError> {
    match fields.remove(name) {
        Some(PersistenceValue::String(value)) => Ok(value),
        Some(_) => Err(ProjectionError::WrongType(name)),
        None => Err(ProjectionError::MissingField(name)),
    }
}

fn take_string_array(
    fields: &mut PersistenceFields,
    name: &'static str,
) -> Result<Vec<String>, ProjectionError> {
    let Some(value) = fields.remove(name) else {
        return Err(ProjectionError::MissingField(name));
    };
    let PersistenceValue::Array(items) = value else {
        return Err(ProjectionError::WrongType(name));
    };
    items
        .into_iter()
        .enumerate()
        .map(|(index, item)| match item {
            PersistenceValue::String(value) => Ok(value),
            _ => Err(ProjectionError::WrongArrayItemType { field: name, index }),
        })
        .collect()
}

fn push_string(bytes: &mut Vec<u8>, value: &str) {
    bytes.extend_from_slice(
        &u64::try_from(value.len())
            .expect("persistence string length fits u64")
            .to_le_bytes(),
    );
    bytes.extend_from_slice(value.as_bytes());
}
