//! Engine event streams read - and reacted to - from inside a real plugin dylib.
//!
//! Two levels. The first sends events by hand and only asks whether a script in
//! another compilation graph can see them at all. The second removes the hand:
//! a real 3D physics world produces a real contact, the publish system puts it
//! on the stream, a script in the dylib polls it and writes its response back
//! into an engine component - the loop a shipped plugin runs.
//!
//! Gated on `acacia-physics3d` because the events a script may read are the
//! physics ones, allowlisted behind that feature.

use acacia_app::App;
use acacia_ecs::{Component, Entity, LocalTransform3D, World};
use acacia_physics3d::events::{
    CollisionEvent3D, ContactPoint3D, JointBrokenEvent3D, TriggerEvent3D, TriggerEventKind3D,
};
use acacia_physics3d::{BodyType3D, Collider3D, Rigidbody3D};
use acacia_physics3d_rapier::PhysicsPlugin3D;
use acacia_scripting_core::glam::Vec3;
use acacia_scripting_core::PendingScriptFields;

use super::{build_fixture, read_counter, read_u32, reset_counters};
use crate::rust_scripts::{run_native_boot_attach, wire_native_rust_scripts};

const LIB: &str = "script_event_plugin";
const RESET: &[u8] = b"script_event_plugin_reset\0";

/// Author `script` on `entity`, exactly as a node loader stages script fields.
fn author(world: &mut World, entity: Entity, script: &str) {
    let mut pending = PendingScriptFields::default();
    pending.insert_authored_fields_with_enabled(
        script.to_owned(),
        acacia_scripting_core::field_tlv::encode_fields(&[]),
        true,
    );
    world.add_component(entity, pending);
}

/// Author `script` on a fresh entity and return it.
fn author_on_new(world: &mut World, script: &str) -> Entity {
    let entity = world.spawn();
    author(world, entity, script);
    entity
}

/// Read one of the fixture's `u64`-returning exported observations.
fn read_u64(app: &App, library: &str, symbol: &[u8]) -> u64 {
    let registry = app
        .world
        .get_resource::<acacia_app::app::DylibRegistry>()
        .expect("DylibRegistry is present after a plugin load");
    // SAFETY: the fixture exports this observation as `extern "C" fn() -> u64`.
    let getter = unsafe { registry.symbol_value::<extern "C" fn() -> u64>(library, symbol) }
        .expect("symbol lookup should not error")
        .expect("symbol should be present");
    getter()
}

/// Scripts inside a real plugin dylib can read engine event streams - on both
/// arms, exclusive and declared.
///
/// The `Events` map is keyed by `TypeId` exactly like the resource map, so it
/// carries the same landmine: the `script-event-plugin` fixture is its own cargo
/// graph, and a stream looked up by the id *it* mints for `TriggerEvent3D` is
/// always empty no matter what the host published. Only a name-keyed lookup that
/// runs the host's own reader reaches the real queue. In-process tests share one
/// compilation graph with the host and pass either way, so this is the test that
/// can catch it.
#[test]
fn scripts_in_a_plugin_dylib_read_engine_event_streams_by_name() {
    const WATCHER: &str = "script_event_plugin::Watcher";
    const LISTENER: &str = "script_event_plugin::Listener";
    // Values no default path produces, so reading them back proves the script
    // reached the host's real batch rather than an empty or defaulted stream.
    const TRIGGERED_BY: u32 = 41;
    const BREAKING_FORCE: f32 = 137.5;

    let _fixture_guard = crate::tests::lock_native_plugin_fixture();
    let dylib = build_fixture("script-event-plugin");
    let mut app = App::new();
    let name = app
        .load_dylib_plugin(&dylib)
        .expect("the event-reading script plugin should load through the native vehicle");
    assert_eq!(name, LIB);
    reset_counters(&app, LIB, RESET);

    // The fixture's contact-responding script declares `write(Rigidbody3D)`, and
    // declared access resolves for *every* registered script at wiring time - so
    // this world needs that column even though nothing here is a physics world.
    app.world
        .register_component::<Rigidbody3D>(Rigidbody3D::name());

    // `Listener` declares `event_read(JointBrokenEvent3D)`, so wiring only
    // succeeds if that name resolves against the host's event allowlist.
    wire_native_rust_scripts(&mut app, &[]).expect("wiring a valid script plugin should succeed");

    PendingScriptFields::register(&mut app.world);
    author_on_new(&mut app.world, WATCHER);
    author_on_new(&mut app.world, LISTENER);
    run_native_boot_attach(&mut app).expect("boot attach should succeed");

    // Publish one event on each stream. Both land in the back buffer; the frame's
    // opening swap makes them the batch this frame's scripts read.
    app.world.register_event::<TriggerEvent3D>();
    app.world.register_event::<JointBrokenEvent3D>();
    app.world.send_event(TriggerEvent3D {
        entity_a: Entity::new(TRIGGERED_BY, 1),
        entity_b: Entity::new(7, 1),
        kind: TriggerEventKind3D::Exit,
    });
    app.world.send_event(JointBrokenEvent3D {
        joint_entity: Entity::new(3, 1),
        body_a: Entity::new(1, 1),
        body_b: Entity::new(2, 1),
        breaking_force: BREAKING_FORCE,
        breaking_torque: 0.0,
    });

    app.run_once();

    // Both scripts ticked, or every assertion below is vacuous.
    assert_eq!(
        read_counter(&app, LIB, b"script_event_plugin_update_count\0"),
        1,
        "the exclusive script must have ticked"
    );
    assert_eq!(
        read_counter(&app, LIB, b"script_event_plugin_declared_update_count\0"),
        1,
        "the declared script's parallel node must have ticked"
    );

    // The exclusive arm: the whole batch, with the host's payload intact.
    assert_eq!(
        read_counter(&app, LIB, b"script_event_plugin_trigger_count\0"),
        1,
        "the script polled TriggerEvent3D and saw nothing: the plugin's TypeId for \
         it is not the host's, so the read must go through the event name seam"
    );
    assert_eq!(
        read_u32(&app, LIB, b"script_event_plugin_trigger_entity\0"),
        TRIGGERED_BY,
        "the script read a trigger event, but not the one the host sent"
    );
    assert_eq!(
        read_u32(&app, LIB, b"script_event_plugin_trigger_kind\0"),
        2,
        "the event's payload must survive the crossing intact (Exit)"
    );

    // The declared arm: same seam, reached through a declared access view.
    assert_eq!(
        read_counter(&app, LIB, b"script_event_plugin_joint_count\0"),
        1,
        "the declared script polled JointBrokenEvent3D and saw nothing"
    );
    assert_eq!(
        f32::from_bits(read_u32(
            &app,
            LIB,
            b"script_event_plugin_joint_force_bits\0"
        )),
        BREAKING_FORCE,
        "the declared script read a joint event, but not the one the host sent"
    );

    // Nothing new is published, so the next frame's swap retires both batches and
    // each script sees an empty stream - one frame's visibility, no replay.
    app.update();
    assert_eq!(
        read_counter(&app, LIB, b"script_event_plugin_update_count\0"),
        2
    );
    assert_eq!(
        read_counter(&app, LIB, b"script_event_plugin_trigger_count\0"),
        0,
        "a batch must be visible for one frame, not redelivered"
    );
    assert_eq!(
        read_counter(&app, LIB, b"script_event_plugin_joint_count\0"),
        0,
        "a batch must be visible for one frame, not redelivered"
    );
}

/// The host's own layout for every type the fixture's contact scripts
/// reinterpret across the plugin boundary.
///
/// Deliberately a copy of the fixture's `fingerprint`/`script_event_plugin_collision_layout`
/// pair rather than a shared helper: the whole point is that two independent
/// compilations compute this from their own view of the types, so sharing code
/// would defeat it.
fn host_collision_layout() -> u64 {
    use std::mem::{align_of, offset_of, size_of};

    const fn fingerprint(parts: &[usize]) -> u64 {
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        let mut part = 0;
        while part < parts.len() {
            let mut byte = 0;
            while byte < 8 {
                hash ^= ((parts[part] >> (byte * 8)) & 0xff) as u64;
                hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
                byte += 1;
            }
            part += 1;
        }
        hash
    }

    fingerprint(&[
        size_of::<CollisionEvent3D>(),
        align_of::<CollisionEvent3D>(),
        offset_of!(CollisionEvent3D, entity_a),
        offset_of!(CollisionEvent3D, entity_b),
        offset_of!(CollisionEvent3D, kind),
        offset_of!(CollisionEvent3D, contact_points),
        offset_of!(CollisionEvent3D, total_normal_impulse),
        offset_of!(CollisionEvent3D, total_tangent_impulse),
        size_of::<ContactPoint3D>(),
        align_of::<ContactPoint3D>(),
        offset_of!(ContactPoint3D, position),
        offset_of!(ContactPoint3D, normal),
        offset_of!(ContactPoint3D, penetration),
        offset_of!(ContactPoint3D, impulse),
        size_of::<Rigidbody3D>(),
        align_of::<Rigidbody3D>(),
        offset_of!(Rigidbody3D, gravity_scale),
        offset_of!(Rigidbody3D, linear_damping),
    ])
}

/// A `LocalTransform3D` at `(x, y, 0)`, unrotated and unscaled.
fn transform_at(x: f32, y: f32) -> LocalTransform3D {
    let mut local = LocalTransform3D::identity();
    local.position = Vec3::new(x, y, 0.0);
    local
}

/// Spawn a dynamic unit-diameter sphere at `(x, y, 0)`.
fn spawn_ball(world: &mut World, x: f32, y: f32) -> Entity {
    let ball = world.spawn();
    world.insert(ball, Rigidbody3D::default());
    world.insert(ball, Collider3D::sphere(0.5));
    let local = transform_at(x, y);
    world.insert(ball, local);
    world.insert(ball, local.to_global());
    ball
}

/// The whole gameplay loop, live: physics produces a contact, the publish
/// system puts it on the ECS stream, a script *in a plugin dylib* polls the
/// stream and writes its response back into the world.
///
/// Everything upstream of this is proven in pieces elsewhere - the physics side
/// by "fix(physics3d): publish collision events to ECS streams", the crossing by
/// the hand-sent test above - and none of those pieces is the thing a user's
/// plugin actually runs. Here nothing is staged: two dynamic spheres are dropped
/// onto a static floor, the sim decides when they touch, and the only reason a
/// script ever reacts is that every link holds.
///
/// `CollisionEvent3D` is used on purpose. It is the event gameplay code reaches
/// for, and unlike the all-`Copy` events the hand-sent test uses it carries a
/// `SmallVec` and a `glam::Vec3` - types whose layout depends on how their
/// crates' features unified, resolved *independently* in the fixture's own
/// workspace and in the host's. The fixture publishes a fingerprint of what it
/// sees and this checks it against the host's before a script is ever attached,
/// so a divergence is a named failure here rather than reinterpreted memory
/// inside `cx.events`.
#[test]
fn a_script_in_a_plugin_dylib_responds_to_a_real_physics_collision() {
    const BOUNCER: &str = "script_event_plugin::Bouncer";
    const BUMPER: &str = "script_event_plugin::Bumper";
    /// Generous: the drop below contacts in roughly thirty fixed steps.
    const MAX_FRAMES: usize = 300;
    /// Drop height. The floor's top face is at y = 0.5 and the balls have
    /// radius 0.5, so contact is one metre down.
    const DROP_FROM: f32 = 2.0;

    let _fixture_guard = crate::tests::lock_native_plugin_fixture();
    let dylib = build_fixture("script-event-plugin");
    let mut app = App::new();
    let name = app
        .load_dylib_plugin(&dylib)
        .expect("the event-reading script plugin should load through the native vehicle");
    assert_eq!(name, LIB);
    reset_counters(&app, LIB, RESET);

    // Before anything reinterprets an event: the plugin's compilation and this
    // one must lay these types out identically.
    assert_eq!(
        read_u64(&app, LIB, b"script_event_plugin_collision_layout\0"),
        host_collision_layout(),
        "the plugin lays CollisionEvent3D out differently from the host, so reading \
         one across the boundary would reinterpret memory. The two graphs resolve \
         smallvec and glam independently (this fixture is its own workspace with its \
         own lock): compare the versions and the resolved features of both - \
         `smallvec/union` and `glam/cuda` each change layout"
    );

    // A real 3D physics world: the plugin registers the contact streams and owns
    // the step that fills them.
    app.add_plugin(PhysicsPlugin3D);

    let floor = app.world.spawn();
    app.world.insert(
        floor,
        Rigidbody3D {
            body_type: BodyType3D::Static,
            ..Rigidbody3D::default()
        },
    );
    app.world
        .insert(floor, Collider3D::cuboid(Vec3::new(10.0, 0.5, 10.0)));
    let floor_transform = transform_at(0.0, 0.0);
    app.world.insert(floor, floor_transform);
    app.world.insert(floor, floor_transform.to_global());

    // Far enough apart to only ever touch the floor, never each other.
    let bouncer_ball = spawn_ball(&mut app.world, -2.0, DROP_FROM);
    let bumper_ball = spawn_ball(&mut app.world, 2.0, DROP_FROM);

    // Wiring resolves `Bumper`'s declared `event_read(CollisionEvent3D)` and
    // `write(Rigidbody3D)`; both columns and the stream exist by now.
    wire_native_rust_scripts(&mut app, &[]).expect("wiring a valid script plugin should succeed");

    PendingScriptFields::register(&mut app.world);
    author(&mut app.world, bouncer_ball, BOUNCER);
    author(&mut app.world, bumper_ball, BUMPER);
    run_native_boot_attach(&mut app).expect("boot attach should succeed");

    // Run until both scripts have responded, counting what the host itself saw on
    // the stream. Streams double-buffer, so a frame's events are the previous
    // frame's batch and the totals have to accumulate rather than sample.
    let mut published = 0usize;
    let mut frames = 0usize;
    app.schedule.initialize(&mut app.world);
    while frames < MAX_FRAMES {
        app.update();
        frames += 1;
        published += app
            .world
            .read_events::<CollisionEvent3D>()
            .map(|events| events.len())
            .unwrap_or_default();
        if read_counter(&app, LIB, b"script_event_plugin_bouncer_hits\0") > 0
            && read_counter(&app, LIB, b"script_event_plugin_bumper_hits\0") > 0
        {
            break;
        }
    }

    // The collision really happened: the engine published contacts of its own
    // accord, so nothing below is asserting against a staged stream.
    assert!(
        published > 0,
        "no CollisionEvent3D reached the stream in {frames} frames - the balls never \
         hit the floor, or the physics publish step did not run"
    );

    // The exclusive arm saw them, with the variable-length payload intact.
    let bouncer_hits = read_counter(&app, LIB, b"script_event_plugin_bouncer_hits\0");
    assert!(
        bouncer_hits > 0,
        "the engine published {published} contact event(s) but the exclusive script \
         in the plugin saw none of them"
    );
    assert!(
        read_counter(&app, LIB, b"script_event_plugin_bouncer_contacts\0") > 0,
        "the script read contact events carrying no contact points: the event's \
         SmallVec did not survive the crossing"
    );

    // And the declared arm, through its resolved access view.
    let bumper_hits = read_counter(&app, LIB, b"script_event_plugin_bumper_hits\0");
    assert!(
        bumper_hits > 0,
        "the declared script in the plugin saw none of the {published} contact event(s)"
    );
    assert!(
        read_counter(&app, LIB, b"script_event_plugin_bumper_contacts\0") > 0,
        "the declared script read contact events carrying no contact points"
    );

    // The point of the whole chain: the response is in the world. Each script
    // pinned its own body's gravity scale to the fixture's sentinel and parked
    // the contact-point count it read in `linear_damping`, so the mutation is
    // both visible host-side and derived from the event payload.
    let landed = f32::from_bits(read_u32(
        &app,
        LIB,
        b"script_event_plugin_landed_gravity_bits\0",
    ));
    for (ball, arm) in [(bouncer_ball, "exclusive"), (bumper_ball, "declared")] {
        let body = app
            .world
            .get::<Rigidbody3D>(ball)
            .expect("the ball keeps its rigidbody");
        assert_eq!(
            body.gravity_scale, landed,
            "the {arm} script saw its collision but its write never reached the world"
        );
        assert!(
            body.linear_damping >= 1.0,
            "the {arm} script's world write must carry the contact-point count it \
             read, got {}",
            body.linear_damping
        );
    }

    // The floor was never scripted, so nothing wrote to it: the responses came
    // from the two attached scripts and not from anything global.
    assert_eq!(
        app.world
            .get::<Rigidbody3D>(floor)
            .expect("the floor keeps its rigidbody")
            .gravity_scale,
        Rigidbody3D::default().gravity_scale
    );
}
