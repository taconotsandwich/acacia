//! A script whose type the loaded assembly lacks waits beside the live ones,
//! through play start and through every reload.

use std::sync::{Arc, Mutex};

use tracing_subscriber::layer::SubscriberExt;

use super::foreign::{field_offset, i32_at};
use super::*;
use acacia_app::App;
use acacia_binary::{Table, Value, binary_value::encode_table};
use acacia_core::Entity;
use acacia_ecs::World;
use acacia_script_fields::PendingScriptFields;
use acacia_script_fields::field_map::FieldMapResource;
use acacia_scripting_core::{ManagedScriptStore, ScriptTypeId, managed_component};

use crate::managed_scripts::test_support::{enter_managed_play_test, start_managed_play};
use crate::{ManagedPlayError, ManagedPlayReloadError};

pub(super) const LIVE: &str = "ScriptTestAssembly.AwakeFieldReader";
const ARRIVING: &str = "ScriptTestAssembly.FieldBoundaryProbe";
const WITHOUT_TYPE: &str = "ScriptTestAssembly.NotInThisAssembly";
/// Its type is loaded, but it binds only to a node with a 2D transform.
pub(super) const UNBINDABLE: &str = "ScriptTestAssembly.Descriptor2DScript";

/// A game with one node, which carries the script [`LIVE`].
fn game_with_a_live_script() -> (App, Entity) {
    crate::retain_managed_pinvoke_exports();
    crate::package_ffi::register();
    let mut app = App::new();
    app.add_plugin(acacia_node::NodePlugin);
    app.add_plugin(acacia_script_cs::ScriptingPlugin);
    let entity = acacia_node::create_node(&mut app.world, acacia_node::NodeDimension::D3);
    author(&mut app.world, entity, LIVE, "Speed", Value::Float(7.5), true);
    (app, entity)
}

pub(super) fn author(world: &mut World, entity: Entity, script: &str, field: &str, value: Value, enabled: bool) {
    let mut pending = world
        .get_component::<PendingScriptFields>(entity)
        .map(|pending| pending.clone())
        .unwrap_or_default();
    pending.insert_authored_fields_with_enabled(
        script.to_owned(),
        encode_table(&Table::from([(field.to_owned(), value)])).unwrap(),
        enabled,
    );
    PendingScriptFields::register(world);
    world.add_component(entity, pending);
}

/// The scripts that wait on `entity`, each with its fields and enabled flag.
fn waiting(world: &World, entity: Entity) -> Vec<(String, Vec<u8>, Option<bool>)> {
    let Some(pending) = world.get_component::<PendingScriptFields>(entity) else {
        return Vec::new();
    };
    let mut waiting: Vec<_> = pending
        .scripts
        .iter()
        .map(|(name, bytes)| (name.clone(), bytes.clone(), pending.is_enabled(name)))
        .collect();
    waiting.sort();
    waiting
}

fn type_id(world: &World, script: &str) -> ScriptTypeId {
    let field_map = world.resource::<FieldMapResource>();
    ScriptTypeId::from_raw_unchecked(field_map.get_by_name(script).expect("the script's metadata").type_id)
}

pub(super) fn is_live(world: &World, entity: Entity, script: &str) -> bool {
    world
        .resource::<ManagedScriptStore>()
        .get(entity, type_id(world, script))
        .is_some_and(|entry| entry.slot().gc_handle != 0)
}

/// The `diagnostic` field of every WARN event.
#[derive(Clone, Default)]
struct Diagnostics(Arc<Mutex<Vec<String>>>);

impl tracing::field::Visit for &Diagnostics {
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        if field.name() == "diagnostic" {
            self.0.lock().unwrap().push(format!("{value:?}"));
        }
    }
}

impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for Diagnostics {
    fn on_event(&self, event: &tracing::Event<'_>, _context: tracing_subscriber::layer::Context<'_, S>) {
        if *event.metadata().level() == tracing::Level::WARN {
            let mut fields = self;
            event.record(&mut fields);
        }
    }
}

/// What `action` returns, and the diagnostics it warns with.
pub(super) fn with_diagnostics<T>(action: impl FnOnce() -> T) -> (T, Vec<String>) {
    let diagnostics = Diagnostics::default();
    let subscriber = tracing_subscriber::registry().with(diagnostics.clone());
    let result = acacia_tracing_test_support::with_subscriber(subscriber, action);
    let diagnostics = diagnostics.0.lock().unwrap().clone();
    (result, diagnostics)
}

#[test]
fn play_starts_beside_a_script_without_a_type() {
    let _managed_play_guard = enter_managed_play_test();
    let (mut app, entity) = game_with_a_live_script();
    author(&mut app.world, entity, WITHOUT_TYPE, "Lives", Value::Integer(3), false);
    let without_type = waiting(&app.world, entity)
        .into_iter()
        .filter(|(name, ..)| name == WITHOUT_TYPE)
        .collect::<Vec<_>>();

    let ((), warned) = with_diagnostics(|| start_managed_play(&mut app, build_managed_reference_scripts().path()));

    assert!(is_live(&app.world, entity, LIVE));
    assert_eq!(waiting(&app.world, entity), without_type);
    assert!(matches!(&warned[..], [one] if one.contains(WITHOUT_TYPE)), "{warned:?}");
    assert_eq!(crate::teardown_managed_play(&mut app.world).expect("play ends"), 1);
}

#[test]
fn a_reload_leaves_a_script_without_a_type_waiting_and_attaches_one_that_has_it() {
    let _managed_play_guard = enter_managed_play_test();
    let (mut app, entity) = game_with_a_live_script();
    start_managed_play(&mut app, build_managed_reference_scripts().path());
    author(&mut app.world, entity, WITHOUT_TYPE, "Lives", Value::Integer(3), false);
    let without_type = waiting(&app.world, entity);

    let (reload, warned) = with_diagnostics(|| crate::reload_managed_play(&mut app));

    let reload = reload.expect("the waiting script does not refuse the reload");
    assert!(matches!(&warned[..], [one] if one.contains(WITHOUT_TYPE)), "{warned:?}");
    assert_eq!((reload.detached_scripts, reload.reattached_scripts), (1, 1));
    assert!(is_live(&app.world, entity, LIVE));
    assert_eq!(waiting(&app.world, entity), without_type);

    author(&mut app.world, entity, ARRIVING, "Health", Value::Integer(9), false);

    let (reload, warned) = with_diagnostics(|| crate::reload_managed_play(&mut app));

    let reload = reload.expect("a script new to the game does not refuse the reload");
    assert_eq!(warned, Vec::<String>::new(), "the same script waits on");
    assert_eq!((reload.detached_scripts, reload.reattached_scripts), (1, 2));
    assert!(is_live(&app.world, entity, LIVE));
    assert!(is_live(&app.world, entity, ARRIVING));
    assert_eq!(waiting(&app.world, entity), without_type);
    let arriving = type_id(&app.world, ARRIVING);
    assert!(!managed_component::is_enabled(&app.world, entity, arriving));
    {
        let field_map = app.world.resource::<FieldMapResource>();
        let health = field_offset(field_map.get_by_name(ARRIVING).unwrap(), "Health");
        let store = app.world.resource::<ManagedScriptStore>();
        let fields = store.get(entity, arriving).unwrap().fixed_fields();
        assert_eq!(i32_at(fields, health), 9);
    }
    assert_eq!(crate::teardown_managed_play(&mut app.world).expect("play ends"), 2);
}

#[test]
fn a_script_that_fails_to_attach_still_refuses_the_reload() {
    let _managed_play_guard = enter_managed_play_test();
    let (mut app, entity) = game_with_a_live_script();
    start_managed_play(&mut app, build_managed_reference_scripts().path());
    author(&mut app.world, entity, WITHOUT_TYPE, "Lives", Value::Integer(3), false);
    author(&mut app.world, entity, UNBINDABLE, "Speed", Value::Float(1.0), true);

    let error = crate::reload_managed_play(&mut app).expect_err("one script does not bind");

    assert!(
        matches!(
            error,
            ManagedPlayError::ReloadStage(ManagedPlayReloadError::ReattachFailed {
                attached: 0,
                attempted: 3,
                failed: 2
            })
        ),
        "{error}"
    );
}
