use std::{
    collections::BTreeSet,
    fmt::Debug,
    sync::{Arc, Mutex},
};

use acacia_app::App;
use acacia_binary::{Table, binary_value::encode_table};
use acacia_ecs::{Phase, Resource, World};
use acacia_runtime::install_pending_script_attach_pass;
use tracing::{
    Event, Level, Subscriber,
    field::{Field, Visit},
};
use tracing_subscriber::{
    Layer,
    layer::{Context, SubscriberExt},
};
use {
    acacia_script_fields::PendingScriptFields,
    acacia_scripting_core::{
        ScriptTypeMap,
        dispatch::{ManagedPlayDispatcher, ScriptDispatchScope},
    },
};

use crate::{
    AcceptanceWorld, ObservationId, ObservationUnit, ObservationValue, ObservedObservation,
    RuntimePlayAdapter,
};

const DIAGNOSTIC_CODE: &str = "ACACIA_RUNTIME_UNROUTED_SCRIPT";
const DIAGNOSTIC_MESSAGE: &str = "pending authored scripts could not be routed";
const SCRIPT_NAME: &str = "Game.Renamed";
const FRAME_COUNT: u32 = 3;

#[derive(Clone, Debug, Eq, PartialEq)]
struct CapturedDiagnostic {
    level: Level,
    message: Option<String>,
    diagnostic_code: Option<String>,
    diagnostic: Option<String>,
}

#[derive(Clone, Default)]
struct DiagnosticCollector {
    diagnostics: Arc<Mutex<Vec<CapturedDiagnostic>>>,
}

#[derive(Default)]
struct FieldCollector {
    message: Option<String>,
    diagnostic_code: Option<String>,
    diagnostic: Option<String>,
}

impl Visit for FieldCollector {
    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        self.record(field, format!("{value:?}").trim_matches('"').to_owned());
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        self.record(field, value.to_owned());
    }
}

impl FieldCollector {
    fn record(&mut self, field: &Field, value: String) {
        match field.name() {
            "message" => self.message = Some(value),
            "diagnostic_code" => self.diagnostic_code = Some(value),
            "diagnostic" => self.diagnostic = Some(value),
            _ => {}
        }
    }
}

impl<S> Layer<S> for DiagnosticCollector
where
    S: Subscriber,
{
    fn on_event(&self, event: &Event<'_>, _context: Context<'_, S>) {
        if *event.metadata().level() != Level::WARN {
            return;
        }
        let mut fields = FieldCollector::default();
        event.record(&mut fields);
        self.diagnostics
            .lock()
            .expect("unroutable diagnostic collector lock must remain usable")
            .push(CapturedDiagnostic {
                level: *event.metadata().level(),
                message: fields.message,
                diagnostic_code: fields.diagnostic_code,
                diagnostic: fields.diagnostic,
            });
    }
}

#[derive(Default)]
struct LaterSentinel(u32);

impl Resource for LaterSentinel {}

struct UnroutableSetup {
    entity: acacia_ecs::Entity,
    authored_payload: Vec<u8>,
    expected_detail: String,
}

#[derive(Debug)]
pub(in crate::scenario) struct UnroutableObservation {
    diagnostics: Vec<CapturedDiagnostic>,
    expected_detail: String,
    sentinel: Option<u32>,
    authored_script_count: u64,
}

impl UnroutableObservation {
    pub(in crate::scenario) fn diagnostic_count(&self) -> u64 {
        self.diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.diagnostic_code.as_deref() == Some(DIAGNOSTIC_CODE))
            .count() as u64
    }

    pub(in crate::scenario) fn diagnostic_name_matches(&self) -> bool {
        let matching = self
            .diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.diagnostic_code.as_deref() == Some(DIAGNOSTIC_CODE))
            .collect::<Vec<_>>();
        matching.as_slice()
            == [&CapturedDiagnostic {
                level: Level::WARN,
                message: Some(DIAGNOSTIC_MESSAGE.to_owned()),
                diagnostic_code: Some(DIAGNOSTIC_CODE.to_owned()),
                diagnostic: Some(self.expected_detail.clone()),
            }]
    }

    pub(in crate::scenario) fn diagnostic_name_actual(&self) -> String {
        if self.diagnostic_name_matches() {
            SCRIPT_NAME.to_owned()
        } else {
            format!("structured diagnostics {:?}", self.diagnostics)
        }
    }

    pub(in crate::scenario) fn sentinel_value(&self) -> i64 {
        self.sentinel.map_or(-1, i64::from)
    }

    pub(in crate::scenario) const fn authored_script_count(&self) -> u64 {
        self.authored_script_count
    }
}

pub(in crate::scenario) fn exercise_unroutable_script(
    adapter: &mut RuntimePlayAdapter,
) -> Result<UnroutableObservation, String> {
    let collector = DiagnosticCollector::default();
    let diagnostics = Arc::clone(&collector.diagnostics);
    let subscriber = tracing_subscriber::registry().with(collector);
    let execution = tracing::subscriber::with_default(subscriber, || {
        adapter.run_constructed(
            FRAME_COUNT,
            configure_unroutable_app,
            project_unroutable_app,
        )
    });
    let captured = diagnostics
        .lock()
        .map_err(|_| "unroutable diagnostic collector lock was poisoned".to_owned())?
        .drain(..)
        .collect();
    let mut observation = execution?;
    observation.diagnostics = captured;
    Ok(observation)
}

fn configure_unroutable_app(app: &mut App) -> Result<UnroutableSetup, String> {
    PendingScriptFields::register(&mut app.world);
    let entity = app.world.spawn();
    let authored_payload = encode_table(&Table::new())
        .map_err(|error| format!("empty authored fields cannot be encoded: {error}"))?;
    let mut pending = PendingScriptFields::default();
    pending.insert_authored_fields(SCRIPT_NAME.to_owned(), authored_payload.clone());
    app.world.add_component(entity, pending);
    install_empty_managed_host(&mut app.world);
    install_pending_script_attach_pass(app);
    app.world.insert_resource(LaterSentinel::default());
    app.add_exclusive_system(Phase::PostRender, |world: &mut World| {
        world
            .get_resource_mut::<LaterSentinel>()
            .expect("later sentinel resource must remain installed")
            .0 += 1;
    });
    let sentinel = app
        .world
        .get_resource::<LaterSentinel>()
        .ok_or_else(|| "later sentinel did not begin installed".to_owned())?;
    if sentinel.0 != 0 {
        return Err(format!(
            "later sentinel began at {} instead of zero",
            sentinel.0
        ));
    }
    let entity_bits = (u64::from(entity.generation()) << 32) | u64::from(entity.index());
    Ok(UnroutableSetup {
        entity,
        authored_payload,
        expected_detail: format!(
            "failed to attach 1/1 authored managed scripts: \
             {SCRIPT_NAME} on entity {entity_bits:#x}: no registered managed script factory"
        ),
    })
}

fn project_unroutable_app(
    app: &App,
    setup: UnroutableSetup,
) -> Result<UnroutableObservation, String> {
    let sentinel = app
        .world
        .get_resource::<LaterSentinel>()
        .map(|sentinel| sentinel.0);
    let authored_script_count = app
        .world
        .get_component::<PendingScriptFields>(setup.entity)
        .map_or(0, |pending| {
            if pending.scripts.get(SCRIPT_NAME) == Some(&setup.authored_payload) {
                pending.scripts.len() as u64
            } else {
                0
            }
        });
    Ok(UnroutableObservation {
        diagnostics: Vec::new(),
        expected_detail: setup.expected_detail,
        sentinel,
        authored_script_count,
    })
}

fn install_empty_managed_host(world: &mut World) {
    world.insert_resource(ManagedPlayDispatcher {
        enter: report_zero_managed_scripts,
        begin_generation: complete_managed_transition,
        begin_exit: complete_managed_transition,
        exit: complete_managed_transition,
        free: ignore_managed_buffer,
    });
    world.insert_resource(ScriptTypeMap::new());
    world.insert_resource(ScriptDispatchScope::new(run_managed_callback));
}

extern "C" fn report_zero_managed_scripts(
    _buffer: *const u8,
    _buffer_len: i32,
    _output: *mut *mut u8,
    _output_len: *mut i32,
) -> i32 {
    0
}

extern "C" fn complete_managed_transition() -> i32 {
    0
}

extern "C" fn ignore_managed_buffer(_buffer: *mut u8) {}

fn run_managed_callback(world: &mut World, callback: &mut dyn FnMut(&mut World)) -> bool {
    callback(world);
    true
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReviewedUnroutableAssertion {
    Diagnostic,
    Sentinel,
    AuthoredScriptField,
}

#[derive(Debug, Default)]
pub(crate) struct ReviewedUnroutableDriver {
    script_prepared: bool,
    sentinel_prepared: bool,
    observation: Option<UnroutableObservation>,
    recorded: BTreeSet<String>,
}

impl AcceptanceWorld {
    pub fn prepare_reviewed_unroutable_script(&mut self) -> Result<(), String> {
        if self.reviewed_unroutable.script_prepared {
            return Err("reviewed unroutable-script Given executed more than once".to_owned());
        }
        if self.scope.plan().scenario_id().as_str() != "runtime-unroutable-script-001" {
            return Err(format!(
                "reviewed unroutable-script binding does not own scenario `{}`",
                self.scope.plan().scenario_id()
            ));
        }
        self.scope.install_constructed_workspace()?;
        self.reviewed_unroutable.script_prepared = true;
        Ok(())
    }

    pub fn prepare_reviewed_unroutable_sentinel(&mut self) -> Result<(), String> {
        if !self.reviewed_unroutable.script_prepared {
            return Err("reviewed unroutable sentinel Given ran before script Given".to_owned());
        }
        if self.reviewed_unroutable.sentinel_prepared {
            return Err("reviewed unroutable sentinel Given executed more than once".to_owned());
        }
        self.reviewed_unroutable.sentinel_prepared = true;
        Ok(())
    }

    pub fn execute_reviewed_unroutable_script(&mut self) -> Result<(), String> {
        if !self.reviewed_unroutable.script_prepared || !self.reviewed_unroutable.sentinel_prepared
        {
            return Err("reviewed unroutable When ran before both Given steps".to_owned());
        }
        if self.reviewed_unroutable.observation.is_some() {
            return Err("reviewed unroutable When executed more than once".to_owned());
        }
        let observation = exercise_unroutable_script(self.scope.runtime_play_mut()?)?;
        self.reviewed_unroutable.observation = Some(observation);
        Ok(())
    }

    pub fn record_reviewed_unroutable(
        &mut self,
        assertion: ReviewedUnroutableAssertion,
    ) -> Result<(), String> {
        match assertion {
            ReviewedUnroutableAssertion::Diagnostic => self.record_unroutable_diagnostic(),
            ReviewedUnroutableAssertion::Sentinel => {
                let value = self.unroutable_observation()?.sentinel_value();
                self.record_unroutable_observation(
                    "sentinel.value",
                    ObservationUnit::Unitless,
                    ObservationValue::I64(value),
                )
            }
            ReviewedUnroutableAssertion::AuthoredScriptField => {
                let value = self.unroutable_observation()?.authored_script_count();
                self.record_unroutable_observation(
                    "authored-script-field.count",
                    ObservationUnit::Count,
                    ObservationValue::U64(value),
                )
            }
        }
    }

    fn record_unroutable_diagnostic(&mut self) -> Result<(), String> {
        for id in ["diagnostic.count", "diagnostic.script-name"] {
            if self.reviewed_unroutable.recorded.contains(id) {
                return Err(format!(
                    "reviewed unroutable observation `{id}` was recorded more than once"
                ));
            }
        }
        let count = self.unroutable_observation()?.diagnostic_count();
        let name = self.unroutable_observation()?.diagnostic_name_actual();
        self.record_unroutable_observation(
            "diagnostic.count",
            ObservationUnit::Count,
            ObservationValue::U64(count),
        )?;
        self.record_unroutable_observation(
            "diagnostic.script-name",
            ObservationUnit::Unitless,
            ObservationValue::Text(name),
        )
    }

    fn unroutable_observation(&self) -> Result<&UnroutableObservation, String> {
        self.reviewed_unroutable
            .observation
            .as_ref()
            .ok_or_else(|| "reviewed unroutable Then ran before When".to_owned())
    }

    fn record_unroutable_observation(
        &mut self,
        id: &'static str,
        unit: ObservationUnit,
        value: ObservationValue,
    ) -> Result<(), String> {
        if !self.reviewed_unroutable.recorded.insert(id.to_owned()) {
            return Err(format!(
                "reviewed unroutable observation `{id}` was recorded more than once"
            ));
        }
        self.scope.record_observation(ObservedObservation::new(
            ObservationId::parse(id).map_err(|error| error.to_string())?,
            unit,
            value,
        ))
    }
}
