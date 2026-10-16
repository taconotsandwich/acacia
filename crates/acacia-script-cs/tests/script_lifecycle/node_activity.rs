/// The managed entry points the node-activity tests drive.
struct ActivityFixture {
    create: extern "C" fn(i32) -> u64,
    request: extern "C" fn(u64, i32),
    take: unsafe extern "C" fn(*mut u8, i32) -> i32,
}

impl ActivityFixture {
    fn resolve(runtime: &CoreClrRuntime, assembly_dll: &Path) -> Self {
        let helper_type = "ScriptTestAssembly.TestHelper, ScriptTestAssembly";
        let pointer = |name: &str| {
            runtime
                .get_function_pointer(assembly_dll, helper_type, name)
                .unwrap_or_else(|error| panic!("{name} must be resolvable: {error:?}"))
        };
        // SAFETY: each pointer is the `UnmanagedCallersOnly` export of the same
        // name, whose signature the binding's type matches.
        unsafe {
            let create: extern "C" fn(i32) -> u64 =
                std::mem::transmute(pointer("CreateActivityScript"));
            let request: extern "C" fn(u64, i32) =
                std::mem::transmute(pointer("RequestActivityToggle"));
            let take: unsafe extern "C" fn(*mut u8, i32) -> i32 =
                std::mem::transmute(pointer("TakeActivityLog"));
            Self {
                create,
                request,
                take,
            }
        }
    }

    fn take_log(&self) -> Vec<String> {
        let mut buffer = vec![0u8; 4096];
        // SAFETY: the export writes at most `buffer.len()` bytes into `buffer`.
        let len = unsafe { (self.take)(buffer.as_mut_ptr(), buffer.len() as i32) };
        let len = usize::try_from(len).expect("the activity log must fit its buffer");
        std::str::from_utf8(&buffer[..len])
            .expect("the activity log is UTF-8")
            .split(',')
            .filter(|event| !event.is_empty())
            .map(str::to_owned)
            .collect()
    }
}

/// A toggler node `t`, a parent `p` with child `c` that each carry
/// `ActivityFirst` then `ActivitySecond`, and an unrelated node `o` with
/// `ActivityFirst`. Types run toggler, first, second by execution order. One
/// frame has run, so every script is started and lifecycle-active.
struct ActivityScene {
    world: World,
    fixture: ActivityFixture,
    t: acacia_core::Entity,
    p: acacia_core::Entity,
    c: acacia_core::Entity,
    o: acacia_core::Entity,
}

fn activity_scene() -> (MutexGuard<'static, ()>, ActivityScene) {
    let (assembly_dll, _) = build_and_get_paths();
    let (serial, mut world) = setup_world_with_fixture_dispatcher(&assembly_dll);
    world.insert_resource(FieldMapResource::from_entries(woven_field_map_entries(
        &assembly_dll,
    )));
    let fixture = ActivityFixture::resolve(shared_host().runtime(), &assembly_dll);

    let lifecycle = CallbackMask::CB_ON_ENABLE | CallbackMask::CB_ON_DISABLE;
    let types = [
        (
            "ScriptTestAssembly.ActivityToggler",
            CallbackMask::CB_UPDATE,
            -1,
        ),
        ("ScriptTestAssembly.ActivityFirst", lifecycle, 0),
        ("ScriptTestAssembly.ActivitySecond", lifecycle, 1),
    ]
    .map(|(name, mask, order)| {
        let type_id = managed_script_type_id(name);
        let mask = CallbackMask(mask | CallbackMask::CB_LATE);
        register_script_type(&mut world, type_id, name, mask);
        world
            .resource_mut::<ScriptTypeMap>()
            .set_execution_order(type_id, order);
        (type_id, mask)
    });

    let [t, p, c, o] =
        [(); 4].map(|()| acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3));
    world.set_parent(c, p);
    let mut attached = Vec::new();
    for (entity, kind) in [(t, 0), (p, 1), (c, 1), (o, 1), (p, 2), (c, 2)] {
        let (type_id, mask) = types[kind as usize];
        add_script_slot(
            &mut world,
            entity,
            type_id,
            (fixture.create)(kind),
            mask,
            false,
            true,
        );
        attached.push((entity, type_id));
    }
    bind_script_attachments(&mut world, attached);
    run_activity_frame(&mut world);
    fixture.take_log();
    (
        serial,
        ActivityScene {
            world,
            fixture,
            t,
            p,
            c,
            o,
        },
    )
}

fn run_activity_frame(world: &mut World) {
    acacia_script_cs::systems::script_active_transitions(world);
    script_update(world, 0.016);
    acacia_script_cs::systems::script_late_update(world, 0.016);
}

/// Run a frame whose toggler `Update` sets `target` active or inactive, then
/// one more frame, returning both frames' trace.
fn toggle_frames(
    scene: &mut ActivityScene,
    target: acacia_core::Entity,
    active: bool,
) -> Vec<String> {
    let bits = (u64::from(target.generation()) << 32) | u64::from(target.index());
    (scene.fixture.request)(bits, i32::from(active));
    run_activity_frame(&mut scene.world);
    run_activity_frame(&mut scene.world);
    scene.fixture.take_log()
}

fn event_at(tag: &str, entity: acacia_core::Entity) -> String {
    format!("{tag}@{}", entity.index())
}

#[test]
fn node_disable_in_update_fires_on_disable_across_the_subtree_by_execution_order_then_attachment_order_before_late_update(
) {
    let (_serial, mut scene) = activity_scene();
    let (t, p, c, o) = (scene.t, scene.p, scene.c, scene.o);

    assert_eq!(
        toggle_frames(&mut scene, p, false),
        [
            event_at("toggler.update", t),
            event_at("first.disable", p),
            event_at("first.disable", c),
            event_at("second.disable", p),
            event_at("second.disable", c),
            event_at("toggler.late", t),
            event_at("first.late", o),
            event_at("toggler.update", t),
            event_at("toggler.late", t),
            event_at("first.late", o),
        ],
        "the flush that applies the toggle fires the subtree's OnDisable, script \
         types in execution order then attachments in order, before LateUpdate"
    );
}

#[test]
fn node_enable_in_update_fires_on_enable_across_the_subtree_by_execution_order_then_attachment_order_before_late_update(
) {
    let (_serial, mut scene) = activity_scene();
    let (t, p, c, o) = (scene.t, scene.p, scene.c, scene.o);
    toggle_frames(&mut scene, p, false);

    assert_eq!(
        toggle_frames(&mut scene, p, true),
        [
            event_at("toggler.update", t),
            event_at("first.enable", p),
            event_at("first.enable", c),
            event_at("second.enable", p),
            event_at("second.enable", c),
            event_at("toggler.late", t),
            event_at("first.late", p),
            event_at("first.late", c),
            event_at("first.late", o),
            event_at("second.late", p),
            event_at("second.late", c),
            event_at("toggler.update", t),
            event_at("toggler.late", t),
            event_at("first.late", p),
            event_at("first.late", c),
            event_at("first.late", o),
            event_at("second.late", p),
            event_at("second.late", c),
        ],
        "the flush that applies the toggle fires the subtree's OnEnable, script \
         types in execution order then attachments in order, before LateUpdate"
    );
}
