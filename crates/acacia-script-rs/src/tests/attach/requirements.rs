//! `#[script(requires(..))]` at attach: what a staged script requires is
//! attached or added before it, and a requirement that cannot be met fails
//! the script and whatever requires it.

use super::*;

static AWAKE_LOG: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());

macro_rules! required_script {
    ($ty:ident, $awake:expr_2021) => {
        #[derive(Default, Clone)]
        struct $ty;

        impl DeserializeFields for $ty {
            fn acacia_deserialize_fields(
                &mut self,
                _fields: &AuthoredScriptFields,
            ) -> Result<(), AuthoredFieldError> {
                Ok(())
            }
        }

        impl Awake for $ty {
            fn awake(&mut self, _cx: &mut ScriptCtx) {
                if let Some(name) = $awake {
                    AWAKE_LOG.lock().unwrap().push(name);
                }
            }
        }
    };
}

required_script!(Health, Some("Health"));
required_script!(Stamina, Some("Stamina"));
required_script!(Hearing, None::<&'static str>);
required_script!(Guard, None::<&'static str>);
required_script!(Shield, None::<&'static str>);

fn stamina() -> &'static str {
    "test_game::Stamina"
}

fn listener() -> &'static str {
    "Listener"
}

fn missing() -> &'static str {
    "Missing"
}

fn guard() -> &'static str {
    "test_game::Guard"
}

struct Listener;

impl acacia_ecs::Component for Listener {
    fn name() -> &'static str {
        "Listener"
    }
}

fn column(registry: &NativeScriptRegistry, name: &str) -> ComponentTypeId {
    registry
        .get(ScriptTypeId::from_name(name))
        .and_then(ScriptTypeEntry::component_type_id)
        .expect("column registered")
}

#[test]
fn native_attach_adds_a_missing_required_script() {
    let records = [
        ScriptRecord {
            requires: &[stamina],
            ..record!(Health, "test_game::Health")
        },
        record!(Stamina, "test_game::Stamina"),
    ];
    let mut registry = registry_of(&records);
    let (mut world, pending_id) = world_for(&mut registry, true);
    let entity = world.spawn();
    stage(&mut world, entity, &[("test_game::Health", b"", true)]);

    let report = attach_pending_native_scripts(&mut world, &registry);

    assert_eq!(report.failures, Vec::new());
    assert_eq!(report.attached, 2);
    assert!(world.has_component_by_id(entity, column(&registry, "test_game::Health")));
    assert!(world.has_component_by_id(entity, column(&registry, "test_game::Stamina")));
    assert!(pending_names(&world, entity, pending_id).is_empty());
    assert_eq!(
        *AWAKE_LOG.lock().unwrap(),
        ["Stamina", "Health"],
        "a required script attaches ahead of the script that requires it, \
         though its name sorts after"
    );

    // A requirement already attached is not attached again.
    let other = world.spawn();
    stage(&mut world, other, &[("test_game::Stamina", b"", true)]);
    assert_eq!(
        attach_pending_native_scripts(&mut world, &registry).attached,
        1
    );
    stage(&mut world, other, &[("test_game::Health", b"", true)]);
    let again = attach_pending_native_scripts(&mut world, &registry);
    assert_eq!((again.attached, again.failures), (1, Vec::new()));
}

#[test]
fn native_attach_finds_a_present_required_engine_component() {
    let records = [ScriptRecord {
        requires: &[listener],
        ..record!(Hearing, "test_game::Hearing")
    }];
    let mut registry = registry_of(&records);
    let (mut world, _) = world_for(&mut registry, true);
    world.register_component::<Listener>("Listener");
    let entity = world.spawn();
    world.add_component(entity, Listener);
    stage(&mut world, entity, &[("test_game::Hearing", b"", true)]);

    let report = attach_pending_native_scripts(&mut world, &registry);

    assert_eq!((report.attached, report.failures), (1, Vec::new()));
}

#[cfg(feature = "node-components")]
#[test]
fn native_attach_adds_a_missing_required_engine_component() {
    let records = [ScriptRecord {
        requires: &[listener],
        ..record!(Hearing, "test_game::Hearing")
    }];
    let mut registry = registry_of(&records);
    let (mut world, _) = world_for(&mut registry, true);
    world.register_component::<Listener>("Listener");
    let mut components = acacia_node::NodeComponentRegistry::new();
    components.register_custom(acacia_node::NodeComponentDescriptor::new(
        "Listener",
        ComponentTypeId::of::<Listener>(),
        Arc::new(
            |world: &mut World, entity: Entity, _: &acacia_binary::Value| {
                world.add_component(entity, Listener);
                Ok(())
            },
        ),
        Vec::new(),
    ));
    world.insert_resource(components);
    let entity = world.spawn();
    stage(&mut world, entity, &[("test_game::Hearing", b"", true)]);

    let report = attach_pending_native_scripts(&mut world, &registry);

    assert_eq!((report.attached, report.failures), (1, Vec::new()));
    assert!(world.get_component::<Listener>(entity).is_some());
}

#[test]
fn native_attach_fails_what_requires_a_component_it_cannot_add() {
    let records = [
        ScriptRecord {
            requires: &[guard],
            ..record!(Shield, "test_game::Shield")
        },
        ScriptRecord {
            requires: &[missing],
            ..record!(Guard, "test_game::Guard")
        },
    ];
    let mut registry = registry_of(&records);
    let (mut world, pending_id) = world_for(&mut registry, true);
    let entity = world.spawn();
    stage(&mut world, entity, &[("test_game::Shield", b"", true)]);

    let report = attach_pending_native_scripts(&mut world, &registry);

    assert_eq!(report.attached, 0);
    let mut failures = report
        .failures
        .iter()
        .map(|failure| (failure.script.as_str(), &failure.error))
        .collect::<Vec<_>>();
    failures.sort_by_key(|(script, _)| *script);
    let [(guard_name, guard_error), (shield_name, shield_error)] = failures[..] else {
        panic!("the script and what requires it both fail: {failures:?}");
    };
    assert_eq!(
        (guard_name, shield_name),
        ("test_game::Guard", "test_game::Shield")
    );
    assert!(
        matches!(guard_error, NativeAttachError::UnmetRequirement(detail) if detail.contains("requires 'Missing'")),
        "{guard_error:?}"
    );
    assert_eq!(
        *shield_error,
        NativeAttachError::UnmetRequirement(
            "requires test_game::Guard, which cannot attach".to_string()
        )
    );
    assert!(!world.has_component_by_id(entity, column(&registry, "test_game::Shield")));
    assert!(!world.has_component_by_id(entity, column(&registry, "test_game::Guard")));
    assert!(
        pending_names(&world, entity, pending_id).is_empty(),
        "the failed script's name is consumed like any native failure"
    );
}
