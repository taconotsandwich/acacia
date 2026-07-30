use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use acacia_storage::PersistenceManager;
use acacia_validation::EvidenceDigest;

use super::super::super::*;
pub(super) use crate::scenario::reviewed_persistence::{
    apply_slot, FixtureLoadError, LivePersistenceState, ProjectionError,
};
use crate::scenario::reviewed_persistence::{
    decode_hex, InspectedSave, InspectedValue, REVIEWED_FORMAT, REVIEWED_SCHEMA,
};

const APPROVED_SAVE_HEX: &str =
    include_str!("../../../../../tests/fixtures/persistence_state/artifacts/approved-save.hex");

pub(super) struct PersistenceHarness {
    pub manager: PersistenceManager,
    pub root: PathBuf,
    pub slot: PathBuf,
}

impl PersistenceHarness {
    pub fn install(scope: &ScenarioScope) -> Self {
        let adapter = scope
            .persistence_store()
            .expect("persistence fixture declares persistence-store");
        let root = adapter.storage_root().to_owned();
        let manager = adapter
            .manager()
            .expect("scenario persistence manager is open")
            .clone();
        let slot = root.join("saves/slot_0.bin");
        Self {
            manager,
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
    persistence_scope_with_clock(ClockControl::None)
}

pub(super) fn wall_clock_persistence_scope() -> (ScenarioScope, PathBuf, Vec<u8>) {
    persistence_scope_with_clock(ClockControl::Wall)
}

fn persistence_scope_with_clock(clock: ClockControl) -> (ScenarioScope, PathBuf, Vec<u8>) {
    let metadata = metadata_with(
        BTreeSet::from([ScenarioAdapter::PersistenceStore]),
        clock,
        RandomnessControl::None,
    );
    let (mut scope, _) = installed_scope_with_metadata("persistence_state", metadata);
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
    decode_hex(APPROVED_SAVE_HEX).expect("reviewed save fixture contains canonical hex")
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
