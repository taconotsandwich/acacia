mod format;

use std::{
    cell::RefCell,
    collections::{BTreeMap, HashMap},
    env, fmt, fs,
    fs::OpenOptions,
    io::{self, Write as _},
    path::{Path, PathBuf},
    rc::Rc,
    time::Instant,
};

use cucumber::{
    cli,
    event::{
        Cucumber as CucumberEvent, Feature as FeatureEvent, Hook, Rule as RuleEvent,
        Scenario as ScenarioEvent, Step as StepEvent,
    },
    parser,
    writer::Writer,
    Event, World,
};

use crate::{contract::valid_kebab_id, ScenarioMetadata};

pub use format::{EvidenceReport, EvidenceSummary, ScenarioEvidence, FINAL_MARKER};

pub const EVIDENCE_ENV: &str = "ACACIA_ACCEPTANCE_EVIDENCE";

#[derive(Clone, Debug)]
struct EvidenceSeed {
    requirement_id: acacia_validation::RequirementId,
    criticality: acacia_validation::RequirementCriticality,
    oracle_class: acacia_validation::OracleClass,
    oracle_independence: acacia_validation::OracleIndependence,
    environment: crate::AcceptanceEnvironment,
    execution_class: crate::ExecutionClass,
}

#[derive(Debug)]
struct RunningScenario {
    seed: EvidenceSeed,
    started_at: Instant,
    failure_reason: Option<String>,
    skipped_reason: Option<String>,
}

#[derive(Debug)]
struct EvidenceAccumulator {
    expected: HashMap<String, EvidenceSeed>,
    running: HashMap<String, RunningScenario>,
    completed: BTreeMap<String, ScenarioEvidence>,
    selected: usize,
    errors: Vec<String>,
    run_finished: bool,
}

impl EvidenceAccumulator {
    fn new(metadata: Vec<ScenarioMetadata>) -> Result<Self, String> {
        let mut expected = HashMap::new();
        for scenario in metadata {
            let seed = EvidenceSeed {
                requirement_id: scenario.requirement_id,
                criticality: scenario.criticality,
                oracle_class: scenario.oracle_class,
                oracle_independence: scenario.oracle_independence,
                environment: scenario.environment,
                execution_class: scenario.execution_class,
            };
            if expected
                .insert(scenario.scenario_id.clone(), seed)
                .is_some()
            {
                return Err(format!(
                    "duplicate evidence metadata for scenario `{}`",
                    scenario.scenario_id
                ));
            }
        }
        Ok(Self {
            expected,
            running: HashMap::new(),
            completed: BTreeMap::new(),
            selected: 0,
            errors: Vec::new(),
            run_finished: false,
        })
    }

    fn start_scenario(&mut self, tags: &[String], started_at: Instant) {
        self.selected += 1;
        let Some(scenario_id) = self.scenario_id(tags) else {
            return;
        };
        if self.running.contains_key(&scenario_id) || self.completed.contains_key(&scenario_id) {
            self.errors.push(format!(
                "duplicate scenario evidence start for `{scenario_id}`"
            ));
            return;
        }
        let Some(seed) = self.expected.get(&scenario_id).cloned() else {
            self.errors.push(format!(
                "selected scenario `{scenario_id}` was absent from validated metadata"
            ));
            return;
        };
        if let Err(error) = validate_runtime_tags(tags, &scenario_id, &seed) {
            self.errors.push(error);
            return;
        }
        self.running.insert(
            scenario_id,
            RunningScenario {
                seed,
                started_at,
                failure_reason: None,
                skipped_reason: None,
            },
        );
    }

    fn fail_scenario(&mut self, tags: &[String], reason: String) {
        let Some(scenario_id) = self.scenario_id(tags) else {
            return;
        };
        let Some(running) = self.running.get_mut(&scenario_id) else {
            self.errors.push(format!(
                "failure event for scenario `{scenario_id}` without a start"
            ));
            return;
        };
        if running.failure_reason.is_none() {
            running.failure_reason = Some(reason);
        }
    }

    fn skip_scenario(&mut self, tags: &[String], reason: String) {
        let Some(scenario_id) = self.scenario_id(tags) else {
            return;
        };
        let Some(running) = self.running.get_mut(&scenario_id) else {
            self.errors.push(format!(
                "skipped event for scenario `{scenario_id}` without a start"
            ));
            return;
        };
        if running.skipped_reason.is_none() {
            running.skipped_reason = Some(reason);
        }
    }

    fn finish_scenario(&mut self, tags: &[String], finished_at: Instant) {
        let Some(scenario_id) = self.scenario_id(tags) else {
            return;
        };
        let Some(running) = self.running.remove(&scenario_id) else {
            self.errors.push(format!(
                "finish event for scenario `{scenario_id}` without a start"
            ));
            return;
        };
        let (outcome, reason) = match (running.failure_reason, running.skipped_reason) {
            (Some(failed), Some(skipped)) => (
                acacia_validation::ValidationOutcome::Failed,
                format!("{failed}; skipped step also observed: {skipped}"),
            ),
            (Some(failed), None) => (acacia_validation::ValidationOutcome::Failed, failed),
            (None, Some(skipped)) => (acacia_validation::ValidationOutcome::Skipped, skipped),
            (None, None) => (
                acacia_validation::ValidationOutcome::Passed,
                "scenario completed without failed or skipped steps".to_owned(),
            ),
        };
        let evidence = ScenarioEvidence {
            scenario_id: scenario_id.clone(),
            requirement_id: running.seed.requirement_id,
            criticality: running.seed.criticality,
            oracle_class: running.seed.oracle_class,
            oracle_independence: running.seed.oracle_independence,
            environment: running.seed.environment,
            execution_class: running.seed.execution_class,
            outcome,
            duration_ms: finished_at
                .saturating_duration_since(running.started_at)
                .as_millis(),
            reason,
        };
        if self
            .completed
            .insert(scenario_id.clone(), evidence)
            .is_some()
        {
            self.errors.push(format!(
                "duplicate completed scenario evidence for `{scenario_id}`"
            ));
        }
    }

    fn scenario_id(&mut self, tags: &[String]) -> Option<String> {
        let ids = tags
            .iter()
            .filter_map(|tag| tag.strip_prefix("scenario:"))
            .collect::<Vec<_>>();
        match ids.as_slice() {
            [id] if valid_kebab_id(id) => Some((*id).to_owned()),
            [id] => {
                self.errors.push(format!(
                    "runtime event carried malformed scenario ID `{id}`"
                ));
                None
            }
            [] => {
                self.errors
                    .push("runtime event lacked a scenario ID".to_owned());
                None
            }
            _ => {
                self.errors
                    .push("runtime event carried duplicate scenario IDs".to_owned());
                None
            }
        }
    }

    fn handle_scenario<W: World>(
        &mut self,
        scenario: &cucumber::gherkin::Scenario,
        event: &ScenarioEvent<W>,
    ) {
        match event {
            ScenarioEvent::Started => {
                self.start_scenario(&scenario.tags, Instant::now());
            }
            ScenarioEvent::Hook(_, Hook::Failed(_, _)) => {
                self.fail_scenario(&scenario.tags, "scenario hook failed".to_owned());
            }
            ScenarioEvent::Step(step, StepEvent::Skipped)
            | ScenarioEvent::Background(step, StepEvent::Skipped) => {
                self.skip_scenario(&scenario.tags, format!("step `{}` was skipped", step.value));
            }
            ScenarioEvent::Step(step, StepEvent::Failed(_, _, _, error))
            | ScenarioEvent::Background(step, StepEvent::Failed(_, _, _, error)) => {
                self.fail_scenario(
                    &scenario.tags,
                    format!("step `{}` failed: {error}", step.value),
                );
            }
            ScenarioEvent::Finished => {
                self.finish_scenario(&scenario.tags, Instant::now());
            }
            ScenarioEvent::Hook(_, _)
            | ScenarioEvent::Step(_, _)
            | ScenarioEvent::Background(_, _)
            | ScenarioEvent::Log(_) => {}
        }
    }

    fn handle_event<W: World>(&mut self, event: parser::Result<Event<CucumberEvent<W>>>) {
        let event = match event {
            Ok(event) => event.into_inner(),
            Err(error) => {
                self.errors.push(format!("Cucumber parser error: {error}"));
                return;
            }
        };
        match event {
            CucumberEvent::Feature(_, FeatureEvent::Scenario(scenario, retryable)) => {
                self.handle_scenario(&scenario, &retryable.event);
            }
            CucumberEvent::Feature(
                _,
                FeatureEvent::Rule(_, RuleEvent::Scenario(scenario, retryable)),
            ) => {
                self.handle_scenario(&scenario, &retryable.event);
            }
            CucumberEvent::Finished => {
                if self.run_finished {
                    self.errors
                        .push("duplicate Cucumber finished event".to_owned());
                }
                self.run_finished = true;
            }
            CucumberEvent::Started
            | CucumberEvent::ParsingFinished { .. }
            | CucumberEvent::Feature(_, _) => {}
        }
    }

    fn finish(&self) -> Result<EvidenceReport, EvidenceAggregationError> {
        let scenarios = self.completed.values().cloned().collect::<Vec<_>>();
        let summary = EvidenceSummary {
            selected: self.selected,
            passed: scenarios
                .iter()
                .filter(|scenario| scenario.outcome == acacia_validation::ValidationOutcome::Passed)
                .count(),
            failed: scenarios
                .iter()
                .filter(|scenario| scenario.outcome == acacia_validation::ValidationOutcome::Failed)
                .count(),
            skipped: scenarios
                .iter()
                .filter(|scenario| {
                    scenario.outcome == acacia_validation::ValidationOutcome::Skipped
                })
                .count(),
        };
        let mut errors = self.errors.clone();
        if !self.run_finished {
            errors.push("Cucumber run did not emit a finished event".to_owned());
        }
        if !self.running.is_empty() {
            errors.push(format!(
                "{} selected scenario(s) never emitted a finish event",
                self.running.len()
            ));
        }
        if self.selected == 0 {
            errors.push("zero scenarios were selected".to_owned());
        }
        if !errors.is_empty() {
            return Err(EvidenceAggregationError {
                message: errors.join("; "),
                summary,
            });
        }
        EvidenceReport::new(scenarios)
            .map_err(|message| EvidenceAggregationError { message, summary })
    }
}

fn validate_runtime_tags(
    tags: &[String],
    scenario_id: &str,
    seed: &EvidenceSeed,
) -> Result<(), String> {
    validate_runtime_metadata_tag(
        tags,
        scenario_id,
        "requirement",
        "requirement:",
        seed.requirement_id.as_str(),
    )?;
    validate_runtime_metadata_tag(
        tags,
        scenario_id,
        "criticality",
        "criticality:",
        crate::contract::criticality_tag(seed.criticality),
    )?;
    validate_runtime_metadata_tag(
        tags,
        scenario_id,
        "oracle",
        "oracle:",
        seed.oracle_class.as_str(),
    )?;
    validate_runtime_metadata_tag(
        tags,
        scenario_id,
        "oracle independence",
        "independence:",
        crate::contract::independence_tag(seed.oracle_independence),
    )?;
    validate_runtime_metadata_tag(
        tags,
        scenario_id,
        "environment",
        "environment:",
        seed.environment.as_str(),
    )?;

    let execution_tags = tags
        .iter()
        .filter(|tag| crate::ExecutionClass::parse_tag(tag).is_some())
        .collect::<Vec<_>>();
    if execution_tags.as_slice() != [seed.execution_class.tag()] {
        return Err(format!(
            "runtime execution class for `{scenario_id}` does not exactly match validated tag `{}`",
            seed.execution_class.tag()
        ));
    }
    Ok(())
}

fn validate_runtime_metadata_tag(
    tags: &[String],
    scenario_id: &str,
    name: &str,
    prefix: &str,
    expected: &str,
) -> Result<(), String> {
    let values = tags
        .iter()
        .filter_map(|tag| tag.strip_prefix(prefix))
        .collect::<Vec<_>>();
    if values.as_slice() != [expected] {
        return Err(format!(
            "runtime {name} metadata for `{scenario_id}` does not exactly match validated tag \
             `@{prefix}{expected}`"
        ));
    }
    Ok(())
}

#[derive(Clone, Debug)]
pub struct ScenarioEvidenceCollector {
    state: Rc<RefCell<EvidenceAccumulator>>,
}

impl ScenarioEvidenceCollector {
    pub fn new(metadata: Vec<ScenarioMetadata>) -> Result<Self, String> {
        Ok(Self {
            state: Rc::new(RefCell::new(EvidenceAccumulator::new(metadata)?)),
        })
    }

    #[must_use]
    pub fn writer(&self) -> ScenarioEvidenceWriter {
        ScenarioEvidenceWriter {
            state: Rc::clone(&self.state),
        }
    }

    pub fn finish(&self) -> Result<EvidenceReport, EvidenceAggregationError> {
        self.state.borrow().finish()
    }
}

#[derive(Clone, Debug)]
pub struct ScenarioEvidenceWriter {
    state: Rc<RefCell<EvidenceAccumulator>>,
}

impl<W: World> Writer<W> for ScenarioEvidenceWriter {
    type Cli = cli::Empty;

    async fn handle_event(
        &mut self,
        event: parser::Result<Event<CucumberEvent<W>>>,
        _: &Self::Cli,
    ) {
        self.state.borrow_mut().handle_event(event);
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EvidenceAggregationError {
    message: String,
    summary: EvidenceSummary,
}

impl EvidenceAggregationError {
    #[must_use]
    pub fn marker(&self) -> String {
        self.summary.marker()
    }
}

impl fmt::Display for EvidenceAggregationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for EvidenceAggregationError {}

#[derive(Debug)]
pub struct EvidenceOutput {
    path: PathBuf,
    temporary_path: PathBuf,
}

impl EvidenceOutput {
    pub fn prepare_from_env() -> Result<Self, String> {
        let value = env::var_os(EVIDENCE_ENV)
            .ok_or_else(|| format!("{EVIDENCE_ENV} must name an evidence output file"))?;
        if value.is_empty() {
            return Err(format!("{EVIDENCE_ENV} must not be empty"));
        }
        Self::prepare(PathBuf::from(value))
    }

    pub(crate) fn prepare(path: PathBuf) -> Result<Self, String> {
        let file_name = path
            .file_name()
            .ok_or_else(|| format!("evidence path {} has no file name", path.display()))?;
        let parent = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        if !parent.is_dir() {
            return Err(format!(
                "evidence parent directory {} does not exist",
                parent.display()
            ));
        }
        let temporary_path = parent.join(format!(
            ".{}.{}.tmp",
            file_name.to_string_lossy(),
            std::process::id()
        ));
        remove_if_present(&path)?;
        remove_if_present(&temporary_path)?;
        Ok(Self {
            path,
            temporary_path,
        })
    }

    pub fn publish(&self, report: &EvidenceReport) -> Result<(), String> {
        let result = self.write_and_rename(report);
        if result.is_err() {
            _ = fs::remove_file(&self.temporary_path);
            _ = fs::remove_file(&self.path);
        }
        result
    }

    fn write_and_rename(&self, report: &EvidenceReport) -> Result<(), String> {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&self.temporary_path)
            .map_err(|error| {
                format!(
                    "create temporary evidence {}: {error}",
                    self.temporary_path.display()
                )
            })?;
        file.write_all(report.encode().as_bytes())
            .map_err(|error| {
                format!(
                    "write temporary evidence {}: {error}",
                    self.temporary_path.display()
                )
            })?;
        file.sync_all().map_err(|error| {
            format!(
                "sync temporary evidence {}: {error}",
                self.temporary_path.display()
            )
        })?;
        drop(file);
        fs::rename(&self.temporary_path, &self.path).map_err(|error| {
            format!(
                "publish evidence {} -> {}: {error}",
                self.temporary_path.display(),
                self.path.display()
            )
        })
    }
}

fn remove_if_present(path: &Path) -> Result<(), String> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("remove stale evidence {}: {error}", path.display())),
    }
}

#[cfg(test)]
mod tests;
