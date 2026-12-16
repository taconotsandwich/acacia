//! `#[script_methods]`: the method table a record carries, and the dispatch the
//! host runs through the published world resource.

use std::sync::Arc;

use acacia_ecs::{ComponentTypeId, Entity, World, WorldAccess};
use acacia_script_host::{access::read_component, ctx::ScriptCtx, storage::register_script_components};
use acacia_script_host::{
    methods::NativeMethodFailure, methods::NativeScriptMethods, methods::ScriptMethods,
    methods::install_native_script_methods,
};
use acacia_scripting_core::ScriptTypeId;
use acacia_scripting_core::native_script_methods::ScriptMethodMatch;

use super::{derived, id_of, load, script, script_methods};

#[script]
#[derive(Clone, Default)]
struct Hatch {
    opened: u32,
    closed: u32,
}

#[script_methods]
impl Hatch {
    fn open(&mut self) {
        self.opened += 1;
    }

    pub fn close(&mut self, ctx: &mut ScriptCtx<'_>) {
        assert!(ctx.is_alive(ctx.entity()));
        self.closed += 1;
    }

    fn r#break(&self) {}
}

fn hatch() -> (World, Entity, ScriptTypeId, ComponentTypeId) {
    let mut registry = load();
    let mut world = World::new();
    register_script_components(&mut world, &mut registry).unwrap();
    let id = id_of(&derived("Hatch"));
    let component = registry.get(id).unwrap().component_type_id().unwrap();
    let entity = world.spawn();
    world
        .add_boxed_component_by_id(entity, component, Box::new(Hatch::default()))
        .unwrap();
    install_native_script_methods(&mut world, Arc::new(registry));
    (world, entity, id, component)
}

#[test]
fn script_methods_lists_ordinal_names_on_the_record() {
    assert_eq!(Hatch::METHODS, ["break", "close", "open"]);
    let registry = load();
    let hatch = registry.get(id_of(&derived("Hatch"))).unwrap();
    assert_eq!(hatch.methods(), ["break", "close", "open"]);
    assert!(hatch.method_thunk().is_some());
    let plain = registry.get(id_of(&derived("Full"))).unwrap();
    assert!(plain.methods().is_empty());
    assert!(plain.method_thunk().is_none());
}

#[test]
fn installed_table_resolves_names_and_invokes_the_live_instance() {
    let (mut world, entity, id, component) = hatch();
    let methods = world.get_resource::<NativeScriptMethods>().unwrap().clone();
    let full = derived("Hatch");
    for (name, matched) in [
        (full.as_str(), ScriptMethodMatch::FullName),
        ("Hatch", ScriptMethodMatch::SimpleName),
    ] {
        let found = methods.lookup(name, "open");
        assert_eq!(found.matched, matched);
        assert_eq!(found.script_type, Some(id));
        assert!(found.has_method);
    }
    assert!(!methods.lookup("Hatch", "lock").has_method);
    assert_eq!(methods.lookup("Full", "open").matched, ScriptMethodMatch::None);

    let invoke = methods.invoker();
    invoke(&mut world, entity, id, "open").unwrap();
    invoke(&mut world, entity, id, "close").unwrap();
    invoke(&mut world, entity, id, "break").unwrap();
    let counts = read_component::<Hatch>(WorldAccess::from_shared(&world), entity, component)
        .map(|hatch| (hatch.opened, hatch.closed));
    assert_eq!(counts, Some((1, 1)));

    assert_eq!(
        invoke(&mut world, entity, id, "lock"),
        Err(NativeMethodFailure::UnknownMethod)
    );
    let bare = world.spawn();
    assert_eq!(
        invoke(&mut world, bare, id, "open"),
        Err(NativeMethodFailure::MissingScript)
    );
    assert_eq!(
        invoke(&mut world, entity, ScriptTypeId::from_raw_unchecked(1), "open"),
        Err(NativeMethodFailure::UnknownScript)
    );
}
