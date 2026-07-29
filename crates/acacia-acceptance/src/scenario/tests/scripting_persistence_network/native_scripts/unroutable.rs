use std::{
    fmt::Debug,
    sync::{Arc, Mutex},
};

use acacia_app::App;
use acacia_ecs::{Phase, Resource, World};
use acacia_runtime::install_pending_script_attach_pass;
use acacia_scripting_core::{
    dispatch::{ManagedPlayDispatcher, ScriptDispatchScope},
    field_tlv::encode_fields,
    PendingScriptFields, ScriptTypeMap,
};
use tracing::{
    field::{Field, Visit},
    Event, Level, Subscriber,
};
use tracing_subscriber::{
    layer::{Context, SubscriberExt},
    Layer,
};

const DIAGNOSTIC_CODE: &str = "ACACIA_RUNTIME_UNROUTED_SCRIPT";
const DIAGNOSTIC_MESSAGE: &str = "pending authored scripts could not be routed";
const SCRIPT_NAME: &str = "Game.Renamed";

#[derive(Debug, PartialEq, Eq)]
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

#[test]
fn public_runtime_app_reports_unroutable_script_once_and_runs_later_sentinel() {
    let mut app = App::new();
    PendingScriptFields::register(&mut app.world);
    let entity = app.world.spawn();
    let authored_payload = encode_fields(&[]);
    let mut pending = PendingScriptFields::default();
    pending.insert_authored_fields(SCRIPT_NAME.to_owned(), authored_payload.clone());
    app.world.add_component(entity, pending);
    install_empty_managed_host(&mut app.world);

    install_pending_script_attach_pass(&mut app);
    app.world.insert_resource(LaterSentinel::default());
    app.add_exclusive_system(Phase::PostRender, |world: &mut World| {
        world
            .get_resource_mut::<LaterSentinel>()
            .expect("later sentinel resource must remain installed")
            .0 += 1;
    });
    assert_eq!(
        app.world
            .get_resource::<LaterSentinel>()
            .expect("later sentinel must begin installed")
            .0,
        0
    );

    let warnings = capture_warnings(|| {
        app.run_once();
        app.update();
        app.update();
    });

    let entity_bits = (u64::from(entity.generation()) << 32) | u64::from(entity.index());
    let expected_detail = format!(
        "failed to attach 1/1 authored managed scripts: \
         {SCRIPT_NAME} on entity {entity_bits:#x}: no registered managed script factory"
    );
    let matching = warnings
        .iter()
        .filter(|warning| warning.diagnostic_code.as_deref() == Some(DIAGNOSTIC_CODE))
        .collect::<Vec<_>>();
    assert_eq!(
        matching,
        [&CapturedDiagnostic {
            level: Level::WARN,
            message: Some(DIAGNOSTIC_MESSAGE.to_owned()),
            diagnostic_code: Some(DIAGNOSTIC_CODE.to_owned()),
            diagnostic: Some(expected_detail),
        }],
        "one stable unroutable identity must emit one structured diagnostic across three frames"
    );
    assert_eq!(
        app.world
            .get_resource::<LaterSentinel>()
            .expect("later sentinel must remain installed")
            .0,
        3,
        "a system inserted after the routing pass must complete every frame"
    );
    let remaining = app
        .world
        .get_component::<PendingScriptFields>(entity)
        .expect("unroutable authored fields must remain pending");
    assert_eq!(
        remaining.scripts.get(SCRIPT_NAME),
        Some(&authored_payload),
        "the exact authored payload must remain available for a later retry"
    );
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

unsafe extern "C" fn report_zero_managed_scripts(
    _buffer: *const u8,
    _buffer_len: i32,
    _output: *mut *mut u8,
    _output_len: *mut i32,
) -> i32 {
    0
}

unsafe extern "C" fn complete_managed_transition() -> i32 {
    0
}

unsafe extern "C" fn ignore_managed_buffer(_buffer: *mut u8) {}

fn run_managed_callback(world: &mut World, callback: &mut dyn FnMut(&mut World)) -> bool {
    callback(world);
    true
}

fn capture_warnings(action: impl FnOnce()) -> Vec<CapturedDiagnostic> {
    let collector = DiagnosticCollector::default();
    let diagnostics = Arc::clone(&collector.diagnostics);
    let subscriber = tracing_subscriber::registry().with(collector);
    tracing::subscriber::with_default(subscriber, action);
    let captured = diagnostics
        .lock()
        .expect("unroutable diagnostic collector lock must remain usable")
        .drain(..)
        .collect();
    captured
}
