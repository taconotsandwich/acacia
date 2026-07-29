use std::{cell::RefCell, collections::BTreeMap, fmt, rc::Rc};

use cucumber::{cli, event::Cucumber as CucumberEvent, parser, writer::Writer, Event, World};

use super::{accumulator::EvidenceAccumulator, EvidenceReport, EvidenceSummary};
use crate::{
    ExecutionPartition, FixtureIdentity, ScenarioExecutionId, ScenarioMetadata, ScenarioPlan,
    ScenarioTeardownSink,
};

#[derive(Clone, Debug)]
pub struct ScenarioEvidenceCollector {
    state: Rc<RefCell<EvidenceAccumulator>>,
    plans: Rc<BTreeMap<ScenarioExecutionId, ScenarioPlan>>,
}

impl ScenarioEvidenceCollector {
    pub fn new(
        metadata: Vec<ScenarioMetadata>,
        fixtures: BTreeMap<String, FixtureIdentity>,
        partition: ExecutionPartition,
    ) -> Result<Self, String> {
        let plan_metadata = metadata.clone();
        let plan_fixtures = fixtures.clone();
        let selected_ids = partition.execution_ids().clone();
        let state = Rc::new(RefCell::new(EvidenceAccumulator::new(
            metadata, fixtures, partition,
        )?));
        let sink_state = Rc::clone(&state);
        let sink = ScenarioTeardownSink::from_recorder(move |scenario_id, report| {
            sink_state.borrow_mut().record_teardown(scenario_id, report)
        });
        let mut plans = BTreeMap::new();
        for metadata in plan_metadata {
            let fixture = plan_fixtures
                .get(metadata.scenario_id.as_str())
                .expect("fixture inventory was validated before plan construction")
                .clone();
            for execution_id in metadata.execution_ids() {
                if !selected_ids.contains(&execution_id) {
                    continue;
                }
                let plan = ScenarioPlan::new(
                    execution_id.clone(),
                    metadata.clone(),
                    fixture.clone(),
                    sink.clone(),
                )?;
                if plans.insert(execution_id.clone(), plan).is_some() {
                    return Err(format!(
                        "duplicate scenario plan for execution identity `{execution_id}`"
                    ));
                }
            }
        }
        if plans.len() != selected_ids.len() {
            let missing = selected_ids
                .iter()
                .filter(|execution_id| !plans.contains_key(*execution_id))
                .map(ToString::to_string)
                .collect::<Vec<_>>();
            return Err(format!(
                "execution partition references identities absent from scenario plans: {missing:?}"
            ));
        }
        Ok(Self {
            state,
            plans: Rc::new(plans),
        })
    }

    #[must_use]
    pub fn writer(&self) -> ScenarioEvidenceWriter {
        ScenarioEvidenceWriter {
            state: Rc::clone(&self.state),
        }
    }

    pub fn scenario_plan(
        &self,
        execution_id: &ScenarioExecutionId,
    ) -> Result<ScenarioPlan, String> {
        self.plans.get(execution_id).cloned().ok_or_else(|| {
            format!(
                "execution identity `{execution_id}` has no plan in the selected execution \
                     partition"
            )
        })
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
    pub(super) message: String,
    pub(super) summary: EvidenceSummary,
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
