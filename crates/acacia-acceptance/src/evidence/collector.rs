use std::{cell::RefCell, collections::BTreeMap, fmt, rc::Rc};

use cucumber::{cli, event::Cucumber as CucumberEvent, parser, writer::Writer, Event, World};

use super::{EvidenceAccumulator, EvidenceReport, EvidenceSummary};
use crate::{
    ExecutionPartition, FixtureIdentity, GherkinScenarioId, ScenarioMetadata, ScenarioPlan,
    ScenarioTeardownSink,
};

#[derive(Clone, Debug)]
pub struct ScenarioEvidenceCollector {
    state: Rc<RefCell<EvidenceAccumulator>>,
    plans: Rc<BTreeMap<String, ScenarioPlan>>,
}

impl ScenarioEvidenceCollector {
    pub fn new(
        metadata: Vec<ScenarioMetadata>,
        fixtures: BTreeMap<String, FixtureIdentity>,
        partition: ExecutionPartition,
    ) -> Result<Self, String> {
        let plan_metadata = metadata.clone();
        let plan_fixtures = fixtures.clone();
        let selected_ids = partition.scenario_ids().clone();
        let state = Rc::new(RefCell::new(EvidenceAccumulator::new(
            metadata, fixtures, partition,
        )?));
        let sink_state = Rc::clone(&state);
        let sink = ScenarioTeardownSink::from_recorder(move |scenario_id, report| {
            sink_state.borrow_mut().record_teardown(scenario_id, report)
        });
        let plans = plan_metadata
            .into_iter()
            .filter(|metadata| selected_ids.contains(metadata.scenario_id.as_str()))
            .map(|metadata| {
                let scenario_id = metadata.scenario_id.to_string();
                let fixture = plan_fixtures
                    .get(&scenario_id)
                    .expect("fixture inventory was validated before plan construction")
                    .clone();
                (
                    scenario_id,
                    ScenarioPlan::new(metadata, fixture, sink.clone()),
                )
            })
            .collect();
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

    pub fn scenario_plan(&self, scenario_id: &GherkinScenarioId) -> Result<ScenarioPlan, String> {
        self.plans
            .get(scenario_id.as_str())
            .cloned()
            .ok_or_else(|| {
                format!("scenario `{scenario_id}` has no plan in the selected execution partition")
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
