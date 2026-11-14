mod observations;

use std::{
    collections::BTreeSet,
    fs,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

use super::{
    InspectedSave, LivePersistenceState, REVIEWED_FORMAT, REVIEWED_SCHEMA, ReviewedSaveError,
    RollbackObservation, apply_slot, decode_hex, expected_inspection, inspect_reviewed_save,
    inspect_save, observe_rollback, reviewed_metadata,
};
use crate::{AcceptanceWorld, FixtureWorkspace};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum PersistenceScenario {
    SemanticSave,
    SemanticLoad,
    CorruptRollback,
    UnsupportedSchemaRollback,
}

impl PersistenceScenario {
    fn parse(value: &str) -> Result<Self, String> {
        match value {
            "runtime-persistence-semantic-save-001" => Ok(Self::SemanticSave),
            "runtime-persistence-semantic-load-001" => Ok(Self::SemanticLoad),
            "runtime-persistence-corrupt-rollback-001" => Ok(Self::CorruptRollback),
            "runtime-persistence-unsupported-schema-rollback-001" => {
                Ok(Self::UnsupportedSchemaRollback)
            }
            other => Err(format!(
                "reviewed persistence binding does not own scenario `{other}`"
            )),
        }
    }

    const fn givens(self) -> &'static [ReviewedPersistenceGiven] {
        match self {
            Self::SemanticSave => &[
                ReviewedPersistenceGiven::ReviewedLiveValues,
                ReviewedPersistenceGiven::EmptySaveSlot,
            ],
            Self::SemanticLoad => &[
                ReviewedPersistenceGiven::IndependentlyAuthoredSave,
                ReviewedPersistenceGiven::SentinelLiveState,
            ],
            Self::CorruptRollback => &[
                ReviewedPersistenceGiven::RecordedLiveState,
                ReviewedPersistenceGiven::CorruptSaveSlot,
            ],
            Self::UnsupportedSchemaRollback => &[
                ReviewedPersistenceGiven::RecordedLiveState,
                ReviewedPersistenceGiven::UnsupportedSchemaSaveSlot,
            ],
        }
    }

    const fn action(self) -> ReviewedPersistenceAction {
        match self {
            Self::SemanticSave => ReviewedPersistenceAction::SaveLiveState,
            Self::SemanticLoad => ReviewedPersistenceAction::LoadApprovedSave,
            Self::CorruptRollback => ReviewedPersistenceAction::LoadCorruptSave,
            Self::UnsupportedSchemaRollback => ReviewedPersistenceAction::LoadUnsupportedSchemaSave,
        }
    }

    const fn is_rollback(self) -> bool {
        matches!(
            self,
            Self::CorruptRollback | Self::UnsupportedSchemaRollback
        )
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReviewedPersistenceGiven {
    ReviewedLiveValues,
    EmptySaveSlot,
    IndependentlyAuthoredSave,
    SentinelLiveState,
    RecordedLiveState,
    CorruptSaveSlot,
    UnsupportedSchemaSaveSlot,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReviewedPersistenceAction {
    SaveLiveState,
    LoadApprovedSave,
    LoadCorruptSave,
    LoadUnsupportedSchemaSave,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReviewedPersistenceAssertion {
    SavedArtifact,
    SavePreservedLiveState,
    LoadedProjection,
    InvalidDataError,
    UnsupportedSchemaError,
    FailedLoadPreservedLiveState,
    FailedLoadPreservedSlot,
}

#[derive(Debug)]
struct SaveObservation {
    inspection: Result<InspectedSave, ReviewedSaveError>,
    info_timestamp: i64,
    info_schema: u32,
    info_metadata: std::collections::BTreeMap<String, String>,
    earliest_timestamp: i64,
    latest_timestamp: i64,
}

#[derive(Debug)]
enum SaveOutcome {
    Written(SaveObservation),
    Rejected(String),
}

#[derive(Debug)]
enum PersistenceResult {
    Save {
        outcome: SaveOutcome,
        live_before: LivePersistenceState,
        live_after: LivePersistenceState,
    },
    Load {
        outcome: Result<(), String>,
        live: LivePersistenceState,
    },
    Rollback(RollbackObservation),
}

#[derive(Debug, Default)]
pub(crate) struct ReviewedPersistenceDriver {
    scenario: Option<PersistenceScenario>,
    given_index: usize,
    live: Option<LivePersistenceState>,
    rollback_input: Option<Vec<u8>>,
    result: Option<PersistenceResult>,
    recorded: BTreeSet<String>,
    controls_recorded: bool,
}

impl AcceptanceWorld {
    pub fn prepare_reviewed_persistence_given(
        &mut self,
        given: ReviewedPersistenceGiven,
    ) -> Result<(), String> {
        if self.reviewed_persistence.scenario.is_none() {
            self.install_reviewed_persistence_fixture()?;
        }
        let scenario = self
            .reviewed_persistence
            .scenario
            .ok_or_else(|| "reviewed persistence scenario was not installed".to_owned())?;
        let expected = scenario
            .givens()
            .get(self.reviewed_persistence.given_index)
            .copied()
            .ok_or_else(|| {
                format!(
                    "scenario `{}` received more reviewed Given steps than its closed contract",
                    self.scope.plan().scenario_id()
                )
            })?;
        if given != expected {
            return Err(format!(
                "scenario `{}` received persistence Given {given:?}; expected {expected:?}",
                self.scope.plan().scenario_id()
            ));
        }

        match given {
            ReviewedPersistenceGiven::ReviewedLiveValues => {
                self.set_reviewed_persistence_live(LivePersistenceState::reviewed())?;
            }
            ReviewedPersistenceGiven::EmptySaveSlot => {
                let slot = self.reviewed_persistence_slot()?;
                if slot
                    .try_exists()
                    .map_err(|error| format!("inspect empty persistence slot: {error}"))?
                {
                    return Err(format!(
                        "reviewed empty persistence slot already exists at {}",
                        slot.display()
                    ));
                }
            }
            ReviewedPersistenceGiven::IndependentlyAuthoredSave => {
                let bytes = self.read_reviewed_save_fixture()?;
                let inspected = inspect_reviewed_save(&bytes)
                    .map_err(|error| format!("inspect independently authored save: {error:?}"))?;
                let expected = expected_inspection(1_700_000_000);
                if inspected != expected {
                    return Err(format!(
                        "independently authored save projection differs from review; \
                         observed={inspected:?}, expected={expected:?}"
                    ));
                }
                self.place_reviewed_persistence_slot(&bytes)?;
            }
            ReviewedPersistenceGiven::SentinelLiveState
            | ReviewedPersistenceGiven::RecordedLiveState => {
                self.set_reviewed_persistence_live(LivePersistenceState::sentinel())?;
            }
            ReviewedPersistenceGiven::CorruptSaveSlot => {
                let mut bytes = self.read_reviewed_save_fixture()?;
                bytes
                    .pop()
                    .ok_or_else(|| "reviewed save fixture is empty".to_owned())?;
                if !matches!(
                    inspect_reviewed_save(&bytes),
                    Err(ReviewedSaveError::Malformed(_))
                ) {
                    return Err(
                        "reviewed corrupt save is not independently classified as malformed"
                            .to_owned(),
                    );
                }
                self.place_reviewed_persistence_slot(&bytes)?;
                self.reviewed_persistence.rollback_input = Some(bytes);
            }
            ReviewedPersistenceGiven::UnsupportedSchemaSaveSlot => {
                let mut bytes = self.read_reviewed_save_fixture()?;
                if bytes.len() < 12 {
                    return Err("reviewed save is too short to hold its schema".to_owned());
                }
                bytes[8..12].copy_from_slice(&u32::MAX.to_le_bytes());
                let inspected = inspect_save(&bytes)
                    .map_err(|error| format!("inspect maximum-schema save container: {error:?}"))?;
                if inspected.format != REVIEWED_FORMAT || inspected.schema != u32::MAX {
                    return Err(format!(
                        "reviewed maximum-schema container is not structurally exact: {inspected:?}"
                    ));
                }
                if inspect_reviewed_save(&bytes)
                    != Err(ReviewedSaveError::UnsupportedSchema {
                        expected: REVIEWED_SCHEMA,
                        actual: u32::MAX,
                    })
                {
                    return Err(
                        "independent inspector did not classify the reviewed maximum-schema container"
                            .to_owned(),
                    );
                }
                self.place_reviewed_persistence_slot(&bytes)?;
                self.reviewed_persistence.rollback_input = Some(bytes);
            }
        }
        self.reviewed_persistence.given_index += 1;
        Ok(())
    }

    pub fn execute_reviewed_persistence_when(
        &mut self,
        action: ReviewedPersistenceAction,
    ) -> Result<(), String> {
        let scenario = self
            .reviewed_persistence
            .scenario
            .ok_or_else(|| "reviewed persistence When ran before Given".to_owned())?;
        if self.reviewed_persistence.given_index != scenario.givens().len() {
            return Err(format!(
                "scenario `{}` executed after {} Given steps; expected {}",
                self.scope.plan().scenario_id(),
                self.reviewed_persistence.given_index,
                scenario.givens().len()
            ));
        }
        if action != scenario.action() {
            return Err(format!(
                "scenario `{}` received persistence action {action:?}; expected {:?}",
                self.scope.plan().scenario_id(),
                scenario.action()
            ));
        }
        if self.reviewed_persistence.result.is_some() {
            return Err("reviewed persistence When executed more than once".to_owned());
        }

        let result = match action {
            ReviewedPersistenceAction::SaveLiveState => self.execute_reviewed_save()?,
            ReviewedPersistenceAction::LoadApprovedSave => self.execute_reviewed_load()?,
            ReviewedPersistenceAction::LoadCorruptSave
            | ReviewedPersistenceAction::LoadUnsupportedSchemaSave => {
                self.execute_reviewed_rollback()?
            }
        };
        self.reviewed_persistence.result = Some(result);
        if scenario.is_rollback() {
            self.record_reviewed_persistence_controls(scenario)?;
        }
        Ok(())
    }

    fn install_reviewed_persistence_fixture(&mut self) -> Result<(), String> {
        let scenario = PersistenceScenario::parse(self.scope.plan().scenario_id().as_str())?;
        let identity = self
            .scope
            .plan()
            .optional_fixture()
            .cloned()
            .ok_or_else(|| {
                format!(
                    "scenario `{}` has no reviewed fixture input authority",
                    self.scope.plan().scenario_id()
                )
            })?;
        let workspace =
            FixtureWorkspace::copy_from_identity(&identity).map_err(|error| error.to_string())?;
        self.scope.install_fixture(workspace)?;
        self.scope.persistence_store()?;
        self.reviewed_persistence.scenario = Some(scenario);
        Ok(())
    }

    fn set_reviewed_persistence_live(&mut self, live: LivePersistenceState) -> Result<(), String> {
        if self.reviewed_persistence.live.replace(live).is_some() {
            return Err("reviewed persistence live state was prepared more than once".to_owned());
        }
        Ok(())
    }

    fn reviewed_persistence_slot(&self) -> Result<PathBuf, String> {
        Ok(self
            .scope
            .persistence_store()?
            .storage_root()
            .join("saves/slot_0.bin"))
    }

    fn read_reviewed_save_fixture(&self) -> Result<Vec<u8>, String> {
        let path = self
            .scope
            .fixture()
            .ok_or_else(|| "reviewed persistence fixture was not installed".to_owned())?
            .working_root()
            .join("artifacts/approved-save.hex");
        let source = fs::read_to_string(&path)
            .map_err(|error| format!("read reviewed save fixture {}: {error}", path.display()))?;
        decode_hex(&source)
    }

    fn place_reviewed_persistence_slot(&self, bytes: &[u8]) -> Result<(), String> {
        let slot = self.reviewed_persistence_slot()?;
        let parent = slot
            .parent()
            .ok_or_else(|| "reviewed persistence slot has no parent".to_owned())?;
        fs::create_dir_all(parent)
            .map_err(|error| format!("create persistence slot directory: {error}"))?;
        fs::write(&slot, bytes).map_err(|error| format!("write persistence slot: {error}"))
    }

    fn execute_reviewed_save(&mut self) -> Result<PersistenceResult, String> {
        let live = self
            .reviewed_persistence
            .live
            .take()
            .ok_or_else(|| "reviewed save has no prepared live state".to_owned())?;
        let live_before = live.clone();
        let earliest_timestamp = unix_seconds()?;
        let write_result = {
            let manager = self.scope.persistence_store()?.manager()?;
            manager.write_save(0, live.payload(), reviewed_metadata())
        };
        let latest_timestamp = unix_seconds()?;
        let outcome = match write_result {
            Ok(info) => {
                let slot = self.reviewed_persistence_slot()?;
                match fs::read(&slot) {
                    Ok(bytes) => SaveOutcome::Written(SaveObservation {
                        inspection: inspect_reviewed_save(&bytes),
                        info_timestamp: info.timestamp_unix_seconds,
                        info_schema: info.schema_version,
                        info_metadata: info.metadata,
                        earliest_timestamp,
                        latest_timestamp,
                    }),
                    Err(error) => SaveOutcome::Rejected(format!(
                        "save returned success but slot {} could not be read: {error}",
                        slot.display()
                    )),
                }
            }
            Err(error) => SaveOutcome::Rejected(format!("{error}")),
        };
        Ok(PersistenceResult::Save {
            outcome,
            live_before,
            live_after: live,
        })
    }

    fn execute_reviewed_load(&mut self) -> Result<PersistenceResult, String> {
        let mut live = self
            .reviewed_persistence
            .live
            .take()
            .ok_or_else(|| "reviewed load has no prepared live state".to_owned())?;
        let outcome = {
            let manager = self.scope.persistence_store()?.manager()?;
            apply_slot(&manager, &mut live).map_err(|error| error.to_string())
        };
        Ok(PersistenceResult::Load { outcome, live })
    }

    fn execute_reviewed_rollback(&mut self) -> Result<PersistenceResult, String> {
        let mut live = self
            .reviewed_persistence
            .live
            .take()
            .ok_or_else(|| "reviewed rollback has no prepared live state".to_owned())?;
        let input = self
            .reviewed_persistence
            .rollback_input
            .take()
            .ok_or_else(|| "reviewed rollback has no prepared slot input".to_owned())?;
        let slot = self.reviewed_persistence_slot()?;
        let observation = {
            let manager = self.scope.persistence_store()?.manager()?;
            observe_rollback(&manager, &slot, &input, &mut live)?
        };
        Ok(PersistenceResult::Rollback(observation))
    }
}

fn unix_seconds() -> Result<i64, String> {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| format!("read save-call wall clock: {error}"))?
        .as_secs();
    i64::try_from(seconds).map_err(|_| "save-call wall clock does not fit i64".to_owned())
}
