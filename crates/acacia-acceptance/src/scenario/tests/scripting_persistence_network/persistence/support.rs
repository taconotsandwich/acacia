use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use acacia_paths::AcaciaPaths;
use acacia_storage::{
    PersistenceError, PersistenceFields, PersistenceManager, PersistenceValue, SaveDocument,
};
use acacia_validation::EvidenceDigest;

use super::super::super::*;
use super::oracle::{InspectedSave, InspectedValue, REVIEWED_FORMAT, REVIEWED_SCHEMA};

const APPROVED_SAVE_HEX: &str =
    include_str!("../../../../../tests/fixtures/persistence_state/artifacts/approved-save.hex");

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct LivePersistenceState {
    pub level: String,
    pub score: i64,
    pub health: i64,
    pub inventory: Vec<String>,
}

impl LivePersistenceState {
    pub fn reviewed() -> Self {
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

    pub fn sentinel() -> Self {
        Self {
            level: "sentinel-level".to_owned(),
            score: -11,
            health: 1,
            inventory: vec!["sentinel-item".to_owned()],
        }
    }

    pub fn fields(&self) -> PersistenceFields {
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
pub(super) enum ProjectionError {
    EmptySlot,
    MissingField(&'static str),
    WrongType(&'static str),
    WrongArrayItemType { field: &'static str, index: usize },
    UnexpectedFields(Vec<String>),
}

#[derive(Debug)]
pub(super) enum FixtureLoadError {
    Persistence(PersistenceError),
    Projection(ProjectionError),
}

pub(super) struct PersistenceHarness {
    pub manager: PersistenceManager,
    pub root: PathBuf,
    pub slot: PathBuf,
}

impl PersistenceHarness {
    pub fn install(scope: &ScenarioScope) -> Self {
        let fixture = scope
            .fixture()
            .expect("persistence harness requires an installed scenario workspace");
        let user_root = scope
            .runtime_play()
            .expect("persistence fixture declares runtime-play")
            .user_data_root();
        let root =
            AcaciaPaths::from_root(user_root).editor_play_user_data_dir(fixture.working_root());
        assert!(root.starts_with(fixture.scenario_root()));
        assert!(!root.starts_with(fixture.working_root()));
        let slot = root.join("saves/slot_0.bin");
        Self {
            manager: PersistenceManager::filesystem(&root, 1),
            root,
            slot,
        }
    }

    pub fn place_slot(&self, bytes: &[u8]) {
        fs::create_dir_all(
            self.slot
                .parent()
                .expect("save slot has a scenario-owned parent"),
        )
        .unwrap();
        fs::write(&self.slot, bytes).unwrap();
    }

    pub fn slot_bytes(&self) -> Vec<u8> {
        fs::read(&self.slot).unwrap()
    }
}

pub(super) fn persistence_scope() -> (ScenarioScope, PathBuf, Vec<u8>) {
    let (mut scope, _) = installed_scope("persistence_state");
    let source_artifact = scope
        .plan()
        .fixture()
        .source_path
        .join("artifacts/approved-save.hex");
    let captured_source = fs::read(&source_artifact).unwrap();
    let scenario_root = install_planned_workspace(&mut scope);
    (scope, scenario_root, captured_source)
}

pub(super) fn assert_source_artifact_unchanged(scope: &ScenarioScope, captured: &[u8]) {
    let source_artifact = scope
        .plan()
        .fixture()
        .source_path
        .join("artifacts/approved-save.hex");
    assert_eq!(fs::read(source_artifact).unwrap(), captured);
}

pub(super) fn approved_save_bytes() -> Vec<u8> {
    let compact = APPROVED_SAVE_HEX
        .bytes()
        .filter(|byte| !byte.is_ascii_whitespace())
        .collect::<Vec<_>>();
    assert_eq!(compact.len() % 2, 0, "reviewed save hex has full bytes");
    compact
        .chunks_exact(2)
        .map(|pair| {
            let high = hex_nibble(pair[0]);
            let low = hex_nibble(pair[1]);
            (high << 4) | low
        })
        .collect()
}

pub(super) fn corrupt_save_bytes() -> Vec<u8> {
    let mut bytes = approved_save_bytes();
    bytes.pop();
    bytes
}

pub(super) fn expected_inspection(timestamp_unix_seconds: i64) -> InspectedSave {
    InspectedSave {
        format: REVIEWED_FORMAT,
        schema: REVIEWED_SCHEMA,
        timestamp_unix_seconds,
        metadata: reviewed_metadata(),
        fields: BTreeMap::from([
            ("health".to_owned(), InspectedValue::Int64(87)),
            (
                "inventory".to_owned(),
                InspectedValue::Array(vec![
                    InspectedValue::String("bronze-key".to_owned()),
                    InspectedValue::String("healing-herb".to_owned()),
                    InspectedValue::String("moon-shard".to_owned()),
                ]),
            ),
            (
                "level".to_owned(),
                InspectedValue::String("forest-temple".to_owned()),
            ),
            ("score".to_owned(), InspectedValue::Int64(4_200)),
        ]),
    }
}

pub(super) fn reviewed_metadata() -> BTreeMap<String, String> {
    BTreeMap::from([
        ("character".to_owned(), "Aria".to_owned()),
        ("checkpoint".to_owned(), "forest-gate".to_owned()),
    ])
}

pub(super) fn apply_slot(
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

pub(super) fn with_schema(mut bytes: Vec<u8>, schema: u32) -> Vec<u8> {
    bytes[8..12].copy_from_slice(&schema.to_le_bytes());
    bytes
}

pub(super) fn digest(bytes: &[u8]) -> EvidenceDigest {
    EvidenceDigest::from_bytes(bytes)
}

pub(super) fn unix_seconds() -> i64 {
    i64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("current time follows Unix epoch")
            .as_secs(),
    )
    .expect("Unix timestamp fits i64")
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

fn hex_nibble(byte: u8) -> u8 {
    match byte {
        b'0'..=b'9' => byte - b'0',
        b'a'..=b'f' => byte - b'a' + 10,
        _ => panic!("reviewed save fixture contains non-canonical hex"),
    }
}

pub(super) fn assert_slot_unchanged(
    harness: &PersistenceHarness,
    expected_bytes: &[u8],
    expected_digest: &EvidenceDigest,
) {
    let actual = harness.slot_bytes();
    assert_eq!(actual, expected_bytes);
    assert_eq!(&digest(&actual), expected_digest);
}

pub(super) fn assert_scenario_owned(root: &Path, scenario_root: &Path, project_root: &Path) {
    assert!(root.starts_with(scenario_root));
    assert!(!root.starts_with(project_root));
}
