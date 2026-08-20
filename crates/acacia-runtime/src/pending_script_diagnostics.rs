use acacia_app::App;

struct PendingScriptAttachPass;

/// Why a pending-script routing pass failed.
///
/// `Unroutable` names authored scripts the engine could not place: a script
/// deleted or renamed since the node was authored, or one no selected script
/// host owns. Those are individually recoverable -- the managed host already
/// warns and skips them -- so the engine warns once, leaves the authored fields
/// on the entity, and keeps going. `Fatal` names a broken engine contract:
/// FFI, managed-call, or response-protocol failure, an absent scripting
/// runtime, or a required-script graph that cannot be ordered. Those still stop
/// a player at boot.
pub(crate) enum PendingScriptRoutingError {
    Unroutable(String),
    Fatal(String),
}

#[derive(Default)]
struct PendingScriptDiagnosticState {
    last_reported: Option<String>,
}

impl acacia_ecs::Resource for PendingScriptDiagnosticState {}

pub fn install_pending_script_attach_pass(app: &mut App) {
    if app.schedule.insert_marker::<PendingScriptAttachPass>() {
        app.add_exclusive_system(
            acacia_ecs::Phase::PostRender,
            run_pending_script_attach_pass,
        );
    }
}

fn run_pending_script_attach_pass(world: &mut acacia_ecs::World) {
    let diagnostic = frame_routing_diagnostic(super::route_pending_scripts(world));
    report_changed_diagnostic(world, diagnostic);
}

fn frame_routing_diagnostic(outcome: Result<(), PendingScriptRoutingError>) -> Option<String> {
    match outcome {
        Ok(()) => None,
        Err(PendingScriptRoutingError::Unroutable(detail)) => Some(detail),
        Err(PendingScriptRoutingError::Fatal(detail)) => {
            panic!("fatal pending-script routing failure: {detail}");
        }
    }
}

/// Apply the boot policy for a routing outcome: an unroutable authored script
/// is reported through the same warn-once diagnostic the per-frame pass uses --
/// so boot and frame report identically and dedupe against each other -- and
/// the boot continues. Anything fatal is handed back for the caller to fail on.
pub(crate) fn absorb_unroutable_scripts(
    world: &mut acacia_ecs::World,
    outcome: Result<(), PendingScriptRoutingError>,
) -> Result<(), String> {
    match outcome {
        Ok(()) => Ok(()),
        Err(PendingScriptRoutingError::Unroutable(detail)) => {
            report_changed_diagnostic(world, Some(detail));
            Ok(())
        }
        Err(PendingScriptRoutingError::Fatal(detail)) => Err(detail),
    }
}

fn report_changed_diagnostic(world: &mut acacia_ecs::World, diagnostic: Option<String>) {
    let Some(diagnostic) = diagnostic else {
        world.remove_resource::<PendingScriptDiagnosticState>();
        return;
    };

    let already_reported = world
        .get_resource::<PendingScriptDiagnosticState>()
        .is_some_and(|state| state.last_reported.as_deref() == Some(diagnostic.as_str()));
    if already_reported {
        return;
    }

    world.insert_resource(PendingScriptDiagnosticState {
        last_reported: Some(diagnostic.clone()),
    });
    tracing::warn!(
        diagnostic_code = "ACACIA_RUNTIME_UNROUTED_SCRIPT",
        diagnostic = %diagnostic,
        "pending authored scripts could not be routed"
    );
}

#[cfg(all(test, feature = "scripting"))]
mod managed_policy_tests {
    use super::*;

    #[test]
    fn frame_policy_reports_only_recoverable_unroutable_scripts() {
        assert_eq!(
            frame_routing_diagnostic(Err(PendingScriptRoutingError::Unroutable(
                "missing factory".to_owned()
            ))),
            Some("missing factory".to_owned())
        );
        assert_eq!(frame_routing_diagnostic(Ok(())), None);
    }

    #[test]
    #[should_panic(expected = "fatal pending-script routing failure: registered script omitted")]
    fn frame_policy_panics_on_integrity_failure() {
        let _ = frame_routing_diagnostic(Err(PendingScriptRoutingError::Fatal(
            "registered script omitted".to_owned(),
        )));
    }
}

pub(super) fn reject_unrouted_script_fields(world: &acacia_ecs::World) -> Result<(), String> {
    let component_id =
        acacia_core::ComponentTypeId::of::<acacia_scripting_core::PendingScriptFields>();
    let owners = world.get_resource::<acacia_scripting_core::ScriptReferenceFieldRegistry>();
    let mut failures = Vec::new();
    for (entity, ptr) in world.iter_component_by_id(component_id) {
        // SAFETY: this column id is the concrete `PendingScriptFields` type id.
        let pending = unsafe { &*(ptr as *const acacia_scripting_core::PendingScriptFields) };
        let node = world
            .get_entity_id(entity)
            .map_or_else(|| format!("{entity:?}"), |id| id.to_string());
        for script_name in pending.scripts.keys() {
            let reason = if owners
                .as_ref()
                .is_some_and(|owners| owners.contains_script(script_name))
            {
                "its selected script host did not consume it"
            } else {
                "no selected script host owns it"
            };
            failures.push(format!("{script_name} on node {node}: {reason}"));
        }
    }
    failures.sort();
    if failures.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "authored script fields remain after every selected script router: {}",
            failures.join("; ")
        ))
    }
}

#[cfg(all(test, not(feature = "scripting"), feature = "scripting-rs"))]
mod tests {
    use std::fmt::Debug;
    use std::sync::{Arc, Mutex};

    use acacia_ecs::World;
    use tracing::{
        field::{Field, Visit},
        Event, Level, Subscriber,
    };
    use tracing_subscriber::{
        layer::{Context, SubscriberExt},
        Layer,
    };

    use super::*;

    const DIAGNOSTIC_CODE: &str = "ACACIA_RUNTIME_UNROUTED_SCRIPT";
    const DIAGNOSTIC_MESSAGE: &str = "pending authored scripts could not be routed";

    #[derive(Debug, PartialEq, Eq)]
    struct CapturedDiagnostic {
        level: Level,
        target: String,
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

    impl Visit for FieldCollector {
        fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
            let value = format!("{value:?}");
            self.record(field, value.trim_matches('"').to_owned());
        }

        fn record_str(&mut self, field: &Field, value: &str) {
            self.record(field, value.to_owned());
        }
    }

    impl<S> Layer<S> for DiagnosticCollector
    where
        S: Subscriber,
    {
        fn on_event(&self, event: &Event<'_>, _context: Context<'_, S>) {
            if *event.metadata().level() == Level::WARN {
                let mut fields = FieldCollector::default();
                event.record(&mut fields);
                self.diagnostics
                    .lock()
                    .expect("diagnostic collection lock must remain usable")
                    .push(CapturedDiagnostic {
                        level: *event.metadata().level(),
                        target: event.metadata().target().to_owned(),
                        message: fields.message,
                        diagnostic_code: fields.diagnostic_code,
                        diagnostic: fields.diagnostic,
                    });
            }
        }
    }

    fn capture_warnings(action: impl FnOnce()) -> Vec<CapturedDiagnostic> {
        let collector = DiagnosticCollector::default();
        let diagnostics = Arc::clone(&collector.diagnostics);
        let subscriber = tracing_subscriber::registry().with(collector);
        tracing::subscriber::with_default(subscriber, action);
        Arc::try_unwrap(diagnostics)
            .expect("diagnostic subscriber must release its collection")
            .into_inner()
            .expect("diagnostic collection lock must remain usable")
    }

    fn assert_pending_diagnostic(diagnostic: &CapturedDiagnostic, expected_detail: &str) {
        assert_eq!(
            diagnostic,
            &CapturedDiagnostic {
                level: Level::WARN,
                target: module_path!().trim_end_matches("::tests").to_owned(),
                message: Some(DIAGNOSTIC_MESSAGE.to_owned()),
                diagnostic_code: Some(DIAGNOSTIC_CODE.to_owned()),
                diagnostic: Some(expected_detail.to_owned()),
            }
        );
    }

    fn unrouted_detail(script_name: &str, entity: acacia_core::Entity) -> String {
        format!(
            "authored script fields remain after every selected script router: \
             {script_name} on node {entity:?}: no selected script host owns it"
        )
    }

    fn app_with_unrouted_script(script_name: &str) -> (App, acacia_core::Entity) {
        let mut app = App::new();
        acacia_scripting_core::PendingScriptFields::register(&mut app.world);
        let entity = app.world.spawn();
        let mut pending = acacia_scripting_core::PendingScriptFields::default();
        pending.insert_authored_fields(script_name.to_owned(), Vec::new());
        app.world.add_component(entity, pending);
        install_pending_script_attach_pass(&mut app);
        (app, entity)
    }

    fn run_three_frames(app: &mut App) {
        app.run_once();
        app.update();
        app.update();
    }

    /// A player data directory carrying one entity whose authored script no
    /// script host owns -- the shape a shipped game takes when a script is
    /// deleted or renamed after the node was authored. Boot is left to the
    /// caller so the diagnostic subscriber can observe it.
    fn staged_boot_app(script_name: &str) -> (App, acacia_core::Entity, tempfile::TempDir) {
        let data_dir = tempfile::tempdir().expect("boot fixture needs a data directory");
        std::fs::write(
            data_dir.path().join("runtime.bin"),
            crate::project_boot::encode_minimal_runtime_manifest(),
        )
        .expect("boot fixture needs a runtime manifest");
        std::fs::write(
            data_dir.path().join("catalog.bin"),
            acacia_loader::BinaryCatalog::encode(&[], &[]),
        )
        .expect("boot fixture needs an asset catalog");

        let mut app = App::new();
        app.add_plugins(acacia_app::MinimalPlugins);
        app.add_plugin(acacia_loader::AssetLoaderPlugin);
        acacia_scripting_core::PendingScriptFields::register(&mut app.world);
        let entity = app.world.spawn();
        let mut pending = acacia_scripting_core::PendingScriptFields::default();
        pending.insert_authored_fields(script_name.to_owned(), Vec::new());
        app.world.add_component(entity, pending);
        (app, entity, data_dir)
    }

    #[test]
    fn boot_warns_once_and_skips_an_unroutable_authored_script() {
        let (mut app, entity, data_dir) = staged_boot_app("Game.Deleted");

        let warnings = capture_warnings(|| {
            crate::project_boot::boot_project_from_data_dir(&mut app, data_dir.path());
        });

        assert!(
            app.world.get_resource::<crate::StartupFailure>().is_none(),
            "one missing authored script must not fail a shipped player's boot"
        );
        assert_eq!(warnings.len(), 1);
        assert_pending_diagnostic(&warnings[0], &unrouted_detail("Game.Deleted", entity));
        let pending = app
            .world
            .get_component::<acacia_scripting_core::PendingScriptFields>(entity)
            .expect("a skipped script must keep its authored fields");
        assert!(pending.scripts.contains_key("Game.Deleted"));
    }

    #[test]
    fn boot_and_frame_passes_report_one_unroutable_script_once() {
        let (mut app, entity, data_dir) = staged_boot_app("Game.Renamed");

        let warnings = capture_warnings(|| {
            crate::project_boot::boot_project_from_data_dir(&mut app, data_dir.path());
            app.run_once();
            app.update();
        });

        assert_eq!(warnings.len(), 1);
        assert_pending_diagnostic(&warnings[0], &unrouted_detail("Game.Renamed", entity));
    }

    #[test]
    fn stable_unroutable_pending_script_reports_exactly_one_warning_over_three_frames() {
        let (mut app, entity) = app_with_unrouted_script("Game.Missing");

        let warnings = capture_warnings(|| run_three_frames(&mut app));

        assert_eq!(warnings.len(), 1);
        assert_pending_diagnostic(&warnings[0], &unrouted_detail("Game.Missing", entity));
    }

    #[test]
    fn unrelated_warning_does_not_match_the_pending_script_diagnostic_contract() {
        let warnings = capture_warnings(|| {
            tracing::warn!(
                diagnostic_code = "ACACIA_RUNTIME_UNRELATED",
                diagnostic = "different failure",
                "unrelated warning"
            );
        });

        assert_eq!(warnings.len(), 1);
        assert_ne!(
            warnings[0].diagnostic_code.as_deref(),
            Some(DIAGNOSTIC_CODE)
        );
        assert_ne!(warnings[0].message.as_deref(), Some(DIAGNOSTIC_MESSAGE));
    }

    #[test]
    fn unroutable_pending_script_fields_survive_for_retry() {
        let (mut app, entity) = app_with_unrouted_script("Game.Retryable");

        capture_warnings(|| run_three_frames(&mut app));

        let pending = app
            .world
            .get_component::<acacia_scripting_core::PendingScriptFields>(entity)
            .expect("unrouted fields must remain pending");
        assert!(pending.scripts.contains_key("Game.Retryable"));
    }

    /// A quarantined script type is absent from the world's script type map, so
    /// routing must reach it through the same individually recoverable lane a
    /// deleted script takes: warn once, keep the authored fields for the reload
    /// that repairs the type, and let the frame continue.
    #[test]
    fn quarantined_pending_script_fields_survive_for_retry() {
        let (mut app, entity) = app_with_unrouted_script("Game.Quarantined");
        let mut quarantine = acacia_scripting_core::ScriptQuarantine::default();
        quarantine.replace([acacia_scripting_core::QuarantinedScript::new(
            "Game.Quarantined",
            "runtime script \"Game.Quarantined\" is absent from the paired behavior manifest",
        )]);
        app.world.insert_resource(quarantine);

        let warnings = capture_warnings(|| run_three_frames(&mut app));

        assert_eq!(warnings.len(), 1);
        assert_pending_diagnostic(&warnings[0], &unrouted_detail("Game.Quarantined", entity));
        let pending = app
            .world
            .get_component::<acacia_scripting_core::PendingScriptFields>(entity)
            .expect("a quarantined script must keep its authored fields");
        assert!(pending.scripts.contains_key("Game.Quarantined"));
        assert!(app
            .world
            .resource::<acacia_scripting_core::ScriptQuarantine>()
            .contains("Game.Quarantined"));
    }

    #[test]
    fn unroutable_pending_script_does_not_stop_later_systems() {
        #[derive(Default)]
        struct SentinelRuns(usize);

        impl acacia_ecs::Resource for SentinelRuns {}

        let (mut app, _) = app_with_unrouted_script("Game.NonFatal");
        app.world.insert_resource(SentinelRuns::default());
        app.add_exclusive_system(acacia_ecs::Phase::PostRender, |world: &mut World| {
            world
                .get_resource_mut::<SentinelRuns>()
                .expect("sentinel resource must exist")
                .0 += 1;
        });

        capture_warnings(|| run_three_frames(&mut app));

        assert_eq!(
            app.world
                .get_resource::<SentinelRuns>()
                .expect("sentinel resource must survive")
                .0,
            3
        );
    }

    #[test]
    fn changed_or_cleared_diagnostic_reports_again() {
        let (mut app, entity) = app_with_unrouted_script("Game.First");

        let warnings = capture_warnings(|| {
            app.run_once();
            app.update();

            let pending = app
                .world
                .get_component_mut::<acacia_scripting_core::PendingScriptFields>(entity)
                .expect("pending fields must remain retryable");
            pending.remove("Game.First");
            pending.insert_authored_fields("Game.Second".to_owned(), Vec::new());
            app.update();

            app.world
                .remove_component::<acacia_scripting_core::PendingScriptFields>(entity);
            app.update();

            let mut pending = acacia_scripting_core::PendingScriptFields::default();
            pending.insert_authored_fields("Game.Second".to_owned(), Vec::new());
            app.world.add_component(entity, pending);
            app.update();
        });

        assert_eq!(warnings.len(), 3);
        assert_pending_diagnostic(&warnings[0], &unrouted_detail("Game.First", entity));
        assert_pending_diagnostic(&warnings[1], &unrouted_detail("Game.Second", entity));
        assert_pending_diagnostic(&warnings[2], &unrouted_detail("Game.Second", entity));
    }
}
