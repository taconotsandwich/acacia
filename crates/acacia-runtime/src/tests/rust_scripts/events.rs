//! The whole gameplay loop, live: a real 3D physics world produces a real
//! contact, the publish system puts it on the ECS stream, a linked `#[script]`
//! polls the stream and writes its response back into an engine component.
//!
//! Everything upstream of this is proven in pieces elsewhere - the physics side
//! by the contact-publishing tests, the declared-access resolution by
//! [`super::registry`] - and none of those pieces is the loop a game actually
//! runs. Nothing here is staged: two dynamic spheres are dropped onto a static
//! floor, the sim decides when they touch, and a script reacts only because
//! every link in the chain holds.
//!
//! The plugin-dylib version of this test also fingerprinted `CollisionEvent3D`'s
//! layout on both sides of the boundary: the fixture was its own cargo graph and
//! resolved `smallvec` and `glam` independently, so a feature-unification
//! divergence would have reinterpreted memory inside `Events::read`. Script and
//! host are one graph now, so there is one layout by construction and the
//! fingerprint has nothing left to compare.
//!
//! Gated on `acacia-physics3d`: the events a script may read are the physics
//! ones, allowlisted behind that feature.

use acacia_core::{BodyType, Vector3};
use acacia_ecs::{Entity, Transform3D, World};
use acacia_physics3d::events::CollisionEvent3D;
use acacia_physics3d::{Collider3D, ColliderShape3D, Rigidbody3D};
use acacia_physics3d_rapier::PhysicsPlugin3D;
use acacia_script_fields::PendingScriptFields;
use glam::Vec3;

use super::fixture_app;
use super::fixtures::{self, BOUNCER, BUMPER, LANDED_GRAVITY_SCALE};
use crate::rust_scripts::{run_native_boot_attach, wire_native_rust_scripts};

/// A `Transform3D` at `(x, y, 0)`, unrotated and unscaled.
fn transform_at(x: f32, y: f32) -> Transform3D {
    let mut local = Transform3D::identity();
    local.set_local_position(Vector3::new(x, y, 0.0));
    local
}

/// Spawn a dynamic unit-diameter sphere at `(x, y, 0)`.
fn spawn_ball(world: &mut World, x: f32, y: f32) -> Entity {
    let ball = world.spawn();
    world.insert(ball, Rigidbody3D::default());
    world.insert(
        ball,
        Collider3D::default().with_shape(ColliderShape3D::Sphere { radius: 0.5 }),
    );
    let local = transform_at(x, y);
    world.insert(ball, local);
    world.insert(ball, local.to_world());
    ball
}

/// Author `script` on `entity`, exactly as a node loader stages script fields.
fn author(world: &mut World, entity: Entity, script: &str) {
    let mut pending = PendingScriptFields::default();
    pending.insert_authored_fields_with_enabled(
        script.to_owned(),
        acacia_binary::binary_value::encode_table(&acacia_binary::Table::new()).unwrap(),
        true,
    );
    world.add_component(entity, pending);
}

/// A linked script responds to a real physics collision, on both arms.
///
/// `CollisionEvent3D` is the event gameplay code reaches for, and unlike the
/// all-`Copy` events it carries a `SmallVec` of contact points - so the contact
/// count each script parks in `linear_damping` proves the variable-length part
/// of the payload reached the script, not just the fixed header.
#[test]
fn a_linked_script_responds_to_a_real_physics_collision() {
    /// Generous: the drop below contacts in roughly thirty fixed steps.
    const MAX_FRAMES: usize = 300;
    /// Drop height. The floor's top face is at y = 0.5 and the balls have
    /// radius 0.5, so contact is one metre down.
    const DROP_FROM: f32 = 2.0;

    let _fixture_guard = fixtures::lock_fixtures();
    fixtures::reset();

    // A real 3D physics world: the plugin registers the contact streams and owns
    // the step that fills them.
    let mut app = fixture_app();
    app.add_plugin(PhysicsPlugin3D);

    let floor = app.world.spawn();
    app.world
        .insert(floor, Rigidbody3D::default().with_body_type(BodyType::Static));
    app.world.insert(
        floor,
        Collider3D::default().with_shape(ColliderShape3D::Box {
            half_extents: Vec3::new(10.0, 0.5, 10.0),
        }),
    );
    let floor_transform = transform_at(0.0, 0.0);
    app.world.insert(floor, floor_transform);
    app.world.insert(floor, floor_transform.to_world());

    // Far enough apart to only ever touch the floor, never each other.
    let bouncer_ball = spawn_ball(&mut app.world, -2.0, DROP_FROM);
    let bumper_ball = spawn_ball(&mut app.world, 2.0, DROP_FROM);

    // Wiring resolves `Bumper`'s declared `event_read(CollisionEvent3D)` and
    // `write(Rigidbody3D)`; both the stream and the column exist by now.
    wire_native_rust_scripts(&mut app).expect("wiring the linked-in scripts should succeed");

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
        if fixtures::bouncer_hits() > 0 && fixtures::bumper_hits() > 0 {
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
    assert!(
        fixtures::bouncer_hits() > 0,
        "the engine published {published} contact event(s) but the exclusive script \
         saw none of them"
    );
    assert!(
        fixtures::bouncer_contacts() > 0,
        "the script read contact events carrying no contact points: the event's \
         SmallVec did not reach it"
    );

    // And the declared arm, through its resolved access view.
    assert!(
        fixtures::bumper_hits() > 0,
        "the declared script saw none of the {published} contact event(s)"
    );
    assert!(
        fixtures::bumper_contacts() > 0,
        "the declared script read contact events carrying no contact points"
    );

    // The point of the whole chain: the response is in the world. Each script
    // pinned its own body's gravity scale to the fixture's sentinel and parked
    // the contact-point count it read in `linear_damping`, so the mutation is
    // both visible from outside the script and derived from the event payload.
    for (ball, arm) in [(bouncer_ball, "exclusive"), (bumper_ball, "declared")] {
        let body = app
            .world
            .get::<Rigidbody3D>(ball)
            .expect("the ball keeps its rigidbody");
        assert_eq!(
            body.gravity_scale(),
            LANDED_GRAVITY_SCALE,
            "the {arm} script saw its collision but its write never reached the world"
        );
        assert!(
            body.linear_damping() >= 1.0,
            "the {arm} script's world write must carry the contact-point count it \
             read, got {}",
            body.linear_damping()
        );
    }

    // The floor was never scripted, so nothing wrote to it: the responses came
    // from the two attached scripts and not from anything global.
    assert_eq!(
        app.world
            .get::<Rigidbody3D>(floor)
            .expect("the floor keeps its rigidbody")
            .gravity_scale(),
        Rigidbody3D::default().gravity_scale()
    );
}
