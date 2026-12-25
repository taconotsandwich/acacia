//! The resource-identity seam, exercised in-process.
//!
//! These cover the *name* half of the seam - derivation, allowlist resolution
//! and caching. The half that only a real plugin can break (the host and the
//! script minting different `TypeId`s for the same resource) is pinned by the
//! dylib-crossing test in `acacia-runtime`, because a unit test here shares one
//! compilation graph with the host and would pass either way.

use alloc::sync::Arc;
use core::any::TypeId;

use acacia_ecs::{Access, Resource, World, WorldAccess};

use crate::access::{EventAccessRegistry, ResourceAccessRegistry};
use crate::ctx::{ScriptCtx, ScriptSeams};
use crate::mask::Callback;

#[derive(Default, PartialEq, Debug)]
struct Score(u32);
impl Resource for Score {}

/// Exposed to scripts but never inserted, to exercise the "allowed, absent" path.
#[derive(Default)]
struct AbsentResource;
impl Resource for AbsentResource {}

/// A resource the host never exposes to scripts: present in the world, but with
/// no entry in the allowlist and therefore no cross-boundary identity.
#[derive(Default)]
struct UnexposedResource;
impl Resource for UnexposedResource {}

/// Seams over an allowlist exposing `Score` and `AbsentResource` (but not
/// `UnexposedResource`), the way boot wiring builds it.
fn seams_exposing_score() -> ScriptSeams {
    let mut resources = ResourceAccessRegistry::new();
    resources.register::<Score>();
    resources.register::<AbsentResource>();
    ScriptSeams::new(Arc::new(resources), Arc::new(EventAccessRegistry::new()))
}

#[test]
fn resources_read_and_mutate_through_generics() {
    let mut world = World::new();
    world.insert_resource(Score(3));
    let entity = world.spawn();

    let seams = seams_exposing_score();
    let mut ctx = ScriptCtx::new(entity, 0.0, 0.0, 0.0, WorldAccess::from_shared(&world), &seams);

    assert_eq!(ctx.resource::<Score>().unwrap().0, 3);
    ctx.resource_mut::<Score>().unwrap().0 = 9;
    assert_eq!(ctx.resource::<Score>().unwrap().0, 9);
    // Exposed but not inserted: the accessor runs and reports absence.
    assert!(ctx.resource::<AbsentResource>().is_none());
}

/// The canonical name is the type's last `::` segment, on both sides of the
/// boundary. It is what the host registers under and what a script resolves
/// through, so the two derivations have to be one function.
#[test]
fn canonical_resource_name_is_the_bare_type_ident() {
    assert_eq!(crate::access::resource_name::<Score>(), "Score");
    assert_eq!(crate::access::resource_name::<acacia_app::Time>(), "Time");
}

/// A resource the host never exposed has no cross-boundary identity, so it reads
/// back as absent even when it is sitting in the world - uniformly in-process and
/// from a plugin, which is the point of routing every read through the seam.
#[test]
fn unexposed_resource_is_unreachable_even_when_present() {
    let mut world = World::new();
    world.insert_resource(Score(3));
    world.insert_resource(UnexposedResource);
    let entity = world.spawn();

    let seams = seams_exposing_score();
    let mut ctx = ScriptCtx::new(entity, 0.0, 0.0, 0.0, WorldAccess::from_shared(&world), &seams);

    assert!(ctx.resource::<UnexposedResource>().is_none());
    assert!(ctx.resource_mut::<UnexposedResource>().is_none());
    // The exposed one beside it still resolves, so this is not a dead seam.
    assert_eq!(ctx.resource::<Score>().unwrap().0, 3);
}

/// A resolved resource is looked up in the allowlist exactly once per type; a
/// miss is not cached, so exposing a resource later would take effect.
#[test]
fn resource_seam_is_looked_up_at_most_once_per_type() {
    let mut world = World::new();
    world.insert_resource(Score(1));
    let entity = world.spawn();

    let seams = seams_exposing_score();
    let mut ctx = ScriptCtx::new(entity, 0.0, 0.0, 0.0, WorldAccess::from_shared(&world), &seams);

    assert_eq!(seams.resources().lookups(), 0);
    let _ = ctx.resource::<Score>();
    assert_eq!(seams.resources().lookups(), 1);
    let _ = ctx.resource::<Score>();
    let _ = ctx.resource_mut::<Score>();
    assert_eq!(
        seams.resources().lookups(),
        1,
        "a cached resource must not re-hit the allowlist"
    );

    // A distinct exposed type costs exactly one more lookup, then caches.
    let _ = ctx.resource::<AbsentResource>();
    assert_eq!(seams.resources().lookups(), 2);
    let _ = ctx.resource::<AbsentResource>();
    assert_eq!(seams.resources().lookups(), 2);

    // A miss is never cached.
    let _ = ctx.resource::<UnexposedResource>();
    let _ = ctx.resource::<UnexposedResource>();
    assert_eq!(seams.resources().lookups(), 4);
}

// ---- The declared arm still gates ------------------------------------------

/// Build a declared-access context over `access`, the shape the parallel runner
/// hands a declared script.
///
/// # Safety
///
/// `world` and `access` must outlive the returned context.
fn declared_ctx<'w>(world: &'w mut World, access: &'w Access, seams: &'w ScriptSeams) -> ScriptCtx<'w> {
    let entity = world.spawn();
    {
        ScriptCtx::new_declared(
            entity,
            0.0,
            0.0,
            0.0,
            WorldAccess::from_shared(world),
            access,
            seams,
            "test_game::Reader",
            Callback::Update,
        )
    }
}

/// A declared read of a resource the script declared is allowed; the value comes
/// back through the same host accessor the exclusive arm uses.
#[test]
fn a_declared_resource_read_is_allowed_and_reaches_the_value() {
    let mut world = World::new();
    world.insert_resource(Score(5));

    let seams = seams_exposing_score();
    // In-process the host id *is* `TypeId::of::<Score>()`, which is what
    // `resolve_script_access` puts in a resolved `Access`; the seam hands the gate
    // that same id from a plugin, where the local `TypeId` would be a different
    // number.
    let mut access = Access::new();
    access.add_resource_read(TypeId::of::<Score>());

    // SAFETY: `world`, `access` and `seams` all outlive `ctx`.
    let ctx = { declared_ctx(&mut world, &access, &seams) };
    assert_eq!(ctx.resource::<Score>().unwrap().0, 5);
}

/// The gate compares the *host* id the seam issued against the resolved `Access`,
/// which is keyed by host ids too - so an undeclared read still raises the
/// designed violation, naming the resource and the clause that would permit it.
#[test]
#[should_panic(expected = "read resource `Score`")]
fn an_undeclared_resource_read_still_raises_the_designed_violation() {
    let mut world = World::new();
    world.insert_resource(Score(5));

    let seams = seams_exposing_score();
    let access = Access::new();
    // SAFETY: `world`, `access` and `seams` all outlive `ctx`.
    let ctx = { declared_ctx(&mut world, &access, &seams) };
    let _ = ctx.resource::<Score>();
}

/// A declared *read* does not license a write.
#[test]
#[should_panic(expected = "add `resource_write(Score)`")]
fn a_read_declaration_does_not_license_a_resource_write() {
    let mut world = World::new();
    world.insert_resource(Score(5));

    let seams = seams_exposing_score();
    // In-process the host id *is* `TypeId::of::<Score>()`, which is what
    // `resolve_script_access` puts in a resolved `Access`; the seam hands the gate
    // that same id from a plugin, where the local `TypeId` would be a different
    // number.
    let mut access = Access::new();
    access.add_resource_read(TypeId::of::<Score>());

    // SAFETY: `world`, `access` and `seams` all outlive `ctx`.
    let mut ctx = { declared_ctx(&mut world, &access, &seams) };
    let _ = ctx.resource_mut::<Score>();
}

// ---- Several resources lent at once ----------------------------------------

#[derive(Default, PartialEq, Debug)]
struct Rounds(u32);
impl Resource for Rounds {}

#[derive(Default, PartialEq, Debug)]
struct Lives(u32);
impl Resource for Lives {}

/// Seams over an allowlist exposing `Score`, `Rounds`, `Lives` and
/// `AbsentResource`, but not `UnexposedResource`.
fn seams_exposing_the_tally() -> ScriptSeams {
    let mut resources = ResourceAccessRegistry::new();
    resources.register::<Score>();
    resources.register::<Rounds>();
    resources.register::<Lives>();
    resources.register::<AbsentResource>();
    ScriptSeams::new(Arc::new(resources), Arc::new(EventAccessRegistry::new()))
}

/// A world holding `Score(1)`, `Rounds(2)`, `Lives(3)` and the unexposed
/// resource.
fn tally_world() -> World {
    let mut world = World::new();
    world.insert_resource(Score(1));
    world.insert_resource(Rounds(2));
    world.insert_resource(Lives(3));
    world.insert_resource(UnexposedResource);
    world
}

#[test]
fn resources_mut_lends_two_resources_for_writing_at_once() {
    let mut world = tally_world();
    let entity = world.spawn();
    let seams = seams_exposing_the_tally();
    let mut ctx = ScriptCtx::new(entity, 0.0, 0.0, 0.0, WorldAccess::from_shared(&world), &seams);

    {
        let (score, rounds) = ctx.resources_mut::<(Score, Rounds)>();
        let (mut score, mut rounds) = (score.unwrap(), rounds.unwrap());
        score.0 += rounds.0;
        rounds.0 = 7;
    }

    assert_eq!(ctx.resource::<Score>().unwrap().0, 3);
    assert_eq!(ctx.resource::<Rounds>().unwrap().0, 7);
}

#[test]
fn resources_mut_lends_three_and_four_resources_in_the_tuple_order() {
    let mut world = tally_world();
    let entity = world.spawn();
    let seams = seams_exposing_the_tally();
    let mut ctx = ScriptCtx::new(entity, 0.0, 0.0, 0.0, WorldAccess::from_shared(&world), &seams);

    {
        let (lives, score, rounds) = ctx.resources_mut::<(Lives, Score, Rounds)>();
        assert_eq!((lives.unwrap().0, score.unwrap().0, rounds.unwrap().0), (3, 1, 2));
    }
    {
        let (rounds, absent, lives, score) = ctx.resources_mut::<(Rounds, AbsentResource, Lives, Score)>();
        assert!(absent.is_none());
        let (mut rounds, mut lives, mut score) = (rounds.unwrap(), lives.unwrap(), score.unwrap());
        rounds.0 = 20;
        lives.0 = 30;
        score.0 = 10;
    }

    assert_eq!(ctx.resource::<Score>().unwrap().0, 10);
    assert_eq!(ctx.resource::<Rounds>().unwrap().0, 20);
    assert_eq!(ctx.resource::<Lives>().unwrap().0, 30);
}

/// Each guard is `None` exactly where `resource_mut` of its type would be:
/// a resource the host does not expose, or one the world does not hold.
#[test]
fn resources_mut_hands_back_none_for_an_unexposed_or_absent_resource() {
    let mut world = tally_world();
    let entity = world.spawn();
    let seams = seams_exposing_the_tally();
    let mut ctx = ScriptCtx::new(entity, 0.0, 0.0, 0.0, WorldAccess::from_shared(&world), &seams);

    {
        let (score, unexposed) = ctx.resources_mut::<(Score, UnexposedResource)>();
        assert_eq!(score.map(|score| score.0), Some(1));
        assert!(unexposed.is_none());
    }

    let (absent, rounds) = ctx.resources_mut::<(AbsentResource, Rounds)>();
    assert!(absent.is_none());
    assert_eq!(rounds.map(|rounds| rounds.0), Some(2));
}

/// The tuple's types must be distinct: a type named twice is a second
/// exclusive borrow of its slot, which the slot's cell refuses.
#[test]
#[should_panic(expected = "already borrowed")]
fn resources_mut_refuses_a_resource_named_twice() {
    let mut world = tally_world();
    let entity = world.spawn();
    let seams = seams_exposing_the_tally();
    let mut ctx = ScriptCtx::new(entity, 0.0, 0.0, 0.0, WorldAccess::from_shared(&world), &seams);

    let _ = ctx.resources_mut::<(Score, Score)>();
}

/// A declared script that declared every resource of the tuple for writing
/// reaches them all.
#[test]
fn a_declared_lend_of_resources_declared_for_writing_reaches_them() {
    let mut world = tally_world();
    let seams = seams_exposing_the_tally();
    let mut access = Access::new();
    access.add_resource_write(TypeId::of::<Score>());
    access.add_resource_write(TypeId::of::<Rounds>());

    let mut ctx = declared_ctx(&mut world, &access, &seams);
    let (score, rounds) = ctx.resources_mut::<(Score, Rounds)>();
    assert_eq!((score.unwrap().0, rounds.unwrap().0), (1, 2));
}

/// Every resource of the tuple goes through the declared write gate: one
/// declared for reading alone faults the lend, naming it.
#[test]
#[should_panic(expected = "add `resource_write(Rounds)`")]
fn a_declared_lend_faults_on_a_resource_declared_for_reading_alone() {
    let mut world = tally_world();
    let seams = seams_exposing_the_tally();
    let mut access = Access::new();
    access.add_resource_write(TypeId::of::<Score>());
    access.add_resource_read(TypeId::of::<Rounds>());

    let mut ctx = declared_ctx(&mut world, &access, &seams);
    let _ = ctx.resources_mut::<(Score, Rounds)>();
}
