use super::*;

// ---- Fixture 10: structural commands stay deferred through attach ----------

static SELF_DESTRUCT_LOG: Mutex<Vec<char>> = Mutex::new(Vec::new());

#[derive(Default, Clone)]
struct SelfDestruct;

impl Drop for SelfDestruct {
    fn drop(&mut self) {
        SELF_DESTRUCT_LOG.lock().unwrap().push('R');
    }
}

impl DeserializeFields for SelfDestruct {
    fn acacia_deserialize_fields(
        &mut self,
        _fields: &AuthoredScriptFields,
    ) -> Result<(), AuthoredFieldError> {
        Ok(())
    }
}

impl Awake for SelfDestruct {
    fn awake(&mut self, cx: &mut ScriptCtx) {
        SELF_DESTRUCT_LOG.lock().unwrap().push('A');
        cx.destroy(cx.entity());
    }
}

impl OnEnable for SelfDestruct {
    fn on_enable(&mut self, _cx: &mut ScriptCtx) {
        SELF_DESTRUCT_LOG.lock().unwrap().push('E');
    }
}

impl OnDisable for SelfDestruct {
    fn on_disable(&mut self, _cx: &mut ScriptCtx) {
        SELF_DESTRUCT_LOG.lock().unwrap().push('D');
    }
}

impl OnDestroy for SelfDestruct {
    fn on_destroy(&mut self, _cx: &mut ScriptCtx) {
        SELF_DESTRUCT_LOG.lock().unwrap().push('X');
    }
}

#[test]
fn attach_defers_self_destruction_through_callbacks_and_teardown() {
    SELF_DESTRUCT_LOG.lock().unwrap().clear();

    let records = [record!(SelfDestruct, "test_game::SelfDestruct")];
    let mut registry = registry_of(&records);
    let (mut world, _pending_id) = world_for(&mut registry, true);
    let registry = Arc::new(registry);
    install_native_script_teardown_observer(&mut world, Arc::clone(&registry));
    let entity = world.spawn();
    stage(
        &mut world,
        entity,
        &[("test_game::SelfDestruct", b"", true)],
    );

    let report = attach_pending_native_scripts(&mut world, &registry);

    assert_eq!(report.attached, 1);
    assert_eq!(
        *SELF_DESTRUCT_LOG.lock().unwrap(),
        vec!['A', 'E', 'D', 'X', 'R'],
        "attach callbacks finish before teardown callbacks and the component drop"
    );
    assert!(
        !world.is_alive(entity),
        "the deferred destroy flushes after attach callbacks"
    );
}

#[derive(Default, Clone)]
struct NestedDestroy;

impl DeserializeFields for NestedDestroy {
    fn acacia_deserialize_fields(
        &mut self,
        _fields: &AuthoredScriptFields,
    ) -> Result<(), AuthoredFieldError> {
        Ok(())
    }
}

impl Awake for NestedDestroy {
    fn awake(&mut self, cx: &mut ScriptCtx) {
        cx.destroy(cx.entity());
    }
}

#[test]
fn attach_inside_ambient_scope_retains_commands_for_outer_owner() {
    let records = [record!(NestedDestroy, "test_game::NestedDestroy")];
    let mut registry = registry_of(&records);
    let (mut world, _pending_id) = world_for(&mut registry, true);
    let entity = world.spawn();
    stage(
        &mut world,
        entity,
        &[("test_game::NestedDestroy", b"", true)],
    );

    // SAFETY: `world` remains live until `ambient` is consumed below.
    let ambient = { DeferredCommandScope::enter_without_write_access(&world) };
    let report = attach_pending_native_scripts(&mut world, &registry);

    assert_eq!(report.attached, 1);
    assert!(script_commands::is_deferred());
    assert!(world.is_alive(entity), "the nested attach must not flush");
    let commands = ambient.commit_and_take();
    assert!(matches!(
        commands.as_slice(),
        [CoreCommand::DespawnRecursive(target)] if *target == entity
    ));
    apply_core_commands(&mut world, commands);
    assert!(!world.is_alive(entity));
}

#[derive(Default, Clone)]
struct QueueBeforeHookPanic;

impl DeserializeFields for QueueBeforeHookPanic {
    fn acacia_deserialize_fields(
        &mut self,
        _fields: &AuthoredScriptFields,
    ) -> Result<(), AuthoredFieldError> {
        Ok(())
    }
}

impl Awake for QueueBeforeHookPanic {
    fn awake(&mut self, cx: &mut ScriptCtx) {
        cx.destroy(cx.entity());
    }
}

#[derive(Default, Clone)]
struct PanickingAttachHook;

impl DeserializeFields for PanickingAttachHook {
    fn acacia_deserialize_fields(
        &mut self,
        _fields: &AuthoredScriptFields,
    ) -> Result<(), AuthoredFieldError> {
        Ok(())
    }
}

fn attach_that_panics_after_queueing() -> (World, NativeScriptRegistry) {
    let records = [
        record!(QueueBeforeHookPanic, "test_game::QueueBeforeHookPanic"),
        record!(PanickingAttachHook, "test_game::PanickingAttachHook"),
    ];
    let mut registry = registry_of(&records);
    let (mut world, _pending_id) = world_for(&mut registry, true);
    let panic_cid = registry
        .get(ScriptTypeId::from_name("test_game::PanickingAttachHook"))
        .unwrap()
        .component_type_id()
        .unwrap();
    world.on_add(
        panic_cid,
        ComponentHook {
            label: "panic_during_native_attach",
            callback: Arc::new(|_, _| panic!("injected attach hook panic")),
        },
    );
    let queues = world.spawn();
    stage(
        &mut world,
        queues,
        &[("test_game::QueueBeforeHookPanic", b"", true)],
    );
    let panics = world.spawn();
    stage(
        &mut world,
        panics,
        &[("test_game::PanickingAttachHook", b"", true)],
    );
    (world, registry)
}

#[test]
fn attach_unwind_discards_commands_and_closes_root_scope() {
    let (mut world, registry) = attach_that_panics_after_queueing();

    let result = catch_unwind(AssertUnwindSafe(|| {
        attach_pending_native_scripts(&mut world, &registry)
    }));

    assert!(result.is_err());
    assert!(!script_commands::is_deferred());
    assert!(script_commands::take_commands().is_empty());
}

#[test]
fn attach_unwind_preserves_ambient_command_prefix() {
    let (mut world, registry) = attach_that_panics_after_queueing();
    let prefix_target = world.spawn();
    // SAFETY: `world` remains live until `ambient` is consumed below.
    let ambient = { DeferredCommandScope::enter_without_write_access(&world) };
    script_commands::push_command(CoreCommand::SetActive {
        entity: prefix_target,
        active: false,
    });

    let result = catch_unwind(AssertUnwindSafe(|| {
        attach_pending_native_scripts(&mut world, &registry)
    }));

    assert!(result.is_err());
    assert!(script_commands::is_deferred());
    let commands = ambient.commit_and_take();
    assert!(matches!(
        commands.as_slice(),
        [CoreCommand::SetActive { entity, active: false }] if *entity == prefix_target
    ));
    apply_core_commands(&mut world, commands);
    assert!(!world.is_active_in_hierarchy(prefix_target));
}
