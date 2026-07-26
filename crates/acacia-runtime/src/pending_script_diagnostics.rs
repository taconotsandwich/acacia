use acacia_app::App;

struct PendingScriptAttachPass;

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
    let diagnostic = super::route_pending_scripts(world).err();
    report_changed_diagnostic(world, diagnostic);
}

fn report_changed_diagnostic(world: &mut acacia_ecs::World, diagnostic: Option<String>) {
    let Some(diagnostic) = diagnostic else {
        world.remove_resource::<PendingScriptDiagnosticState>();
        return;
    };

    let already_reported = world
        .get_resource::<PendingScriptDiagnosticState>()
        .and_then(|state| state.last_reported.as_deref())
        == Some(diagnostic.as_str());
    if already_reported {
        return;
    }

    world.insert_resource(PendingScriptDiagnosticState {
        last_reported: Some(diagnostic.clone()),
    });
    tracing::error!(
        diagnostic = %diagnostic,
        "pending authored scripts could not be routed"
    );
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
            let reason = if owners.is_some_and(|owners| owners.contains_script(script_name)) {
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
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    use acacia_ecs::World;
    use tracing::{Event, Level, Subscriber};
    use tracing_subscriber::{
        layer::{Context, SubscriberExt},
        Layer,
    };

    use super::*;

    #[derive(Clone, Default)]
    struct ErrorCounter {
        errors: Arc<AtomicUsize>,
    }

    impl<S> Layer<S> for ErrorCounter
    where
        S: Subscriber,
    {
        fn on_event(&self, event: &Event<'_>, _context: Context<'_, S>) {
            if *event.metadata().level() == Level::ERROR {
                self.errors.fetch_add(1, Ordering::SeqCst);
            }
        }
    }

    fn with_error_counter(action: impl FnOnce()) -> usize {
        let counter = ErrorCounter::default();
        let errors = Arc::clone(&counter.errors);
        let subscriber = tracing_subscriber::registry().with(counter);
        tracing::subscriber::with_default(subscriber, action);
        errors.load(Ordering::SeqCst)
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

    #[test]
    fn stable_unroutable_pending_script_reports_exactly_one_error_over_three_frames() {
        let (mut app, _) = app_with_unrouted_script("Game.Missing");

        let errors = with_error_counter(|| run_three_frames(&mut app));

        assert_eq!(errors, 1);
    }

    #[test]
    fn unroutable_pending_script_fields_survive_for_retry() {
        let (mut app, entity) = app_with_unrouted_script("Game.Retryable");

        with_error_counter(|| run_three_frames(&mut app));

        let pending = app
            .world
            .get_component::<acacia_scripting_core::PendingScriptFields>(entity)
            .expect("unrouted fields must remain pending");
        assert!(pending.scripts.contains_key("Game.Retryable"));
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

        with_error_counter(|| run_three_frames(&mut app));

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

        let errors = with_error_counter(|| {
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

        assert_eq!(errors, 3);
    }
}
