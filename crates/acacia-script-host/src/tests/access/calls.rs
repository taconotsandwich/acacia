//! Call types in declared access: how [`AccessDeclaration`] folds the claims of
//! the call types a script declares into its record's lists and layout claims,
//! and that the folded record resolves to the access those claims describe.
//!
//! [`folded`] evaluates a declaration in `const` items, the way the `#[script]`
//! expansion sizes and fills the record's statics.

use crate::registry::records::{
    AccessList, CLAIM_AXIS_COMPONENT_READ, CLAIM_AXIS_COMPONENT_WRITE, CLAIM_AXIS_EVENT_READ, CLAIM_AXIS_RESOURCE_READ,
    CLAIM_AXIS_RESOURCE_WRITE, LayoutClaim,
};

use super::*;

/// Reads the clock and the position; writes the score.
struct Scorer;

impl CallAccess for Scorer {
    const READ: &'static [LayoutClaim] = &[
        layout_claim::<TimeRes>("TimeRes", CLAIM_AXIS_RESOURCE_READ),
        layout_claim::<Position>("Position", CLAIM_AXIS_COMPONENT_READ),
    ];
    const WRITE: &'static [LayoutClaim] = &[layout_claim::<ScoreRes>("ScoreRes", CLAIM_AXIS_RESOURCE_WRITE)];
}

/// Reads the score, the position and the bumps; writes the position and the
/// velocity.
struct Walker;

impl CallAccess for Walker {
    const READ: &'static [LayoutClaim] = &[
        layout_claim::<ScoreRes>("ScoreRes", CLAIM_AXIS_RESOURCE_READ),
        layout_claim::<Position>("Position", CLAIM_AXIS_COMPONENT_READ),
        layout_claim::<Bumped>("Bumped", CLAIM_AXIS_EVENT_READ),
    ];
    const WRITE: &'static [LayoutClaim] = &[
        layout_claim::<Position>("Position", CLAIM_AXIS_COMPONENT_WRITE),
        layout_claim::<Velocity>("Velocity", CLAIM_AXIS_COMPONENT_WRITE),
    ];
}

/// Claims the clock with a layout that is not the host's.
struct Skewed;

impl CallAccess for Skewed {
    const READ: &'static [LayoutClaim] = &[layout_claim::<u64>("TimeRes", CLAIM_AXIS_RESOURCE_READ)];
    const WRITE: &'static [LayoutClaim] = &[];
}

/// Reaches nothing: calls that only compute.
struct Inert;

impl CallAccess for Inert {
    const READ: &'static [LayoutClaim] = &[];
    const WRITE: &'static [LayoutClaim] = &[];
}

/// Writes on an axis that is not a `CLAIM_AXIS_*` value.
struct OffAxis;

impl CallAccess for OffAxis {
    const READ: &'static [LayoutClaim] = &[];
    const WRITE: &'static [LayoutClaim] = &[layout_claim::<ScoreRes>("ScoreRes", 5)];
}

/// Nothing written on any axis.
const NONE: [AccessList; 5] = [&[], &[], &[], &[], &[]];

/// The record's five lists and its layout claims, evaluated in `const` items.
type Folded = ([Vec<&'static str>; 5], Vec<LayoutClaim>);

/// Fold a declaration the way the `#[script]` expansion does: in `const`
/// items whose array lengths are the declaration's own lengths.
macro_rules! folded {
    ($declaration:expr) => {{
        const DECLARATION: AccessDeclaration = $declaration;
        const CR: [&str; DECLARATION.list_len(CLAIM_AXIS_COMPONENT_READ)] = DECLARATION.list(CLAIM_AXIS_COMPONENT_READ);
        const CW: [&str; DECLARATION.list_len(CLAIM_AXIS_COMPONENT_WRITE)] =
            DECLARATION.list(CLAIM_AXIS_COMPONENT_WRITE);
        const RR: [&str; DECLARATION.list_len(CLAIM_AXIS_RESOURCE_READ)] = DECLARATION.list(CLAIM_AXIS_RESOURCE_READ);
        const RW: [&str; DECLARATION.list_len(CLAIM_AXIS_RESOURCE_WRITE)] = DECLARATION.list(CLAIM_AXIS_RESOURCE_WRITE);
        const ER: [&str; DECLARATION.list_len(CLAIM_AXIS_EVENT_READ)] = DECLARATION.list(CLAIM_AXIS_EVENT_READ);
        const CLAIMS: [LayoutClaim; DECLARATION.claims_len()] = DECLARATION.claims();
        let folded: Folded = (
            [CR.to_vec(), CW.to_vec(), RR.to_vec(), RW.to_vec(), ER.to_vec()],
            CLAIMS.to_vec(),
        );
        folded
    }};
}

/// A record for `T` holding `folded`'s lists and claims.
fn folded_record<T: Default + Clone + Send + Sync + 'static>(name: &'static str, folded: &Folded) -> ScriptRecord {
    let [cr, cw, rr, rw, er] = &folded.0;
    ScriptRecord {
        layout_claims: Vec::leak(folded.1.clone()),
        ..record_ev::<T>(name, cr, cw, rr, rw, er)
    }
}

/// Register and resolve `record` alone.
fn resolve_one(record: ScriptRecord) -> (NativeScriptRegistry, World, Result<(), AccessResolveError>) {
    let mut registry = registry_of(&[record]);
    let world = world_with(&mut registry);
    let outcome = resolve_access(&world, &mut registry);
    (registry, world, outcome)
}

#[test]
fn a_declaration_without_call_types_keeps_what_it_writes() {
    let (lists, claims) = folded!(AccessDeclaration {
        lists: [&["Position", "Position"], &["Health"], &["TimeRes"], &[], &["Bumped"]],
        claims: &[layout_claim::<TimeRes>("TimeRes", CLAIM_AXIS_RESOURCE_READ)],
        reads: &[],
        writes: &[],
    });

    assert_eq!(
        lists,
        [
            vec!["Position", "Position"],
            vec!["Health"],
            vec!["TimeRes"],
            vec![],
            vec!["Bumped"]
        ]
    );
    assert_eq!(claims, [layout_claim::<TimeRes>("TimeRes", CLAIM_AXIS_RESOURCE_READ)]);
}

#[test]
fn a_read_call_type_adds_its_reads_after_the_written_names() {
    let (lists, claims) = folded!(AccessDeclaration {
        lists: [&["Velocity"], &[], &[], &[], &[]],
        claims: &[],
        reads: &[Scorer::READ],
        writes: &[],
    });

    assert_eq!(
        lists,
        [vec!["Velocity", "Position"], vec![], vec!["TimeRes"], vec![], vec![]]
    );
    assert_eq!(claims, Scorer::READ);
}

#[test]
fn a_write_call_type_adds_its_reads_and_its_writes() {
    let (lists, claims) = folded!(AccessDeclaration {
        lists: NONE,
        claims: &[],
        reads: &[Scorer::READ],
        writes: &[Scorer::WRITE],
    });

    assert_eq!(
        lists,
        [vec!["Position"], vec![], vec!["TimeRes"], vec!["ScoreRes"], vec![]]
    );
    assert_eq!(claims, [Scorer::READ, Scorer::WRITE].concat());
}

#[test]
fn a_claimed_or_written_write_covers_a_claimed_read_of_the_same_name() {
    let (lists, claims) = folded!(AccessDeclaration {
        lists: NONE,
        claims: &[],
        reads: &[Scorer::READ, Walker::READ],
        writes: &[Walker::WRITE],
    });

    assert_eq!(
        lists,
        [
            vec![],
            vec!["Position", "Velocity"],
            vec!["TimeRes", "ScoreRes"],
            vec![],
            vec!["Bumped"]
        ]
    );
    assert_eq!(
        claims,
        [
            Scorer::READ[0],
            Walker::READ[0],
            Walker::READ[2],
            Walker::WRITE[0],
            Walker::WRITE[1]
        ]
    );

    let (lists, claims) = folded!(AccessDeclaration {
        lists: [&[], &["Position"], &[], &["TimeRes"], &[]],
        claims: &[layout_claim::<TimeRes>("TimeRes", CLAIM_AXIS_RESOURCE_WRITE)],
        reads: &[Scorer::READ],
        writes: &[],
    });

    assert_eq!(lists, [vec![], vec!["Position"], vec![], vec!["TimeRes"], vec![]]);
    assert_eq!(claims, [layout_claim::<TimeRes>("TimeRes", CLAIM_AXIS_RESOURCE_WRITE)]);
}

#[test]
fn a_name_already_written_or_claimed_on_its_axis_joins_once() {
    let (lists, claims) = folded!(AccessDeclaration {
        lists: [&["Position"], &[], &["TimeRes"], &[], &[]],
        claims: &[layout_claim::<TimeRes>("TimeRes", CLAIM_AXIS_RESOURCE_READ)],
        reads: &[Scorer::READ, Walker::READ, Scorer::READ],
        writes: &[],
    });

    assert_eq!(
        lists,
        [
            vec!["Position"],
            vec![],
            vec!["TimeRes", "ScoreRes"],
            vec![],
            vec!["Bumped"]
        ]
    );
    assert_eq!(
        claims,
        [
            layout_claim::<TimeRes>("TimeRes", CLAIM_AXIS_RESOURCE_READ),
            Walker::READ[0],
            Walker::READ[2]
        ]
    );
}

#[test]
fn a_read_call_type_resolves_to_reads_alone() {
    let folded = folded!(AccessDeclaration {
        lists: NONE,
        claims: &[],
        reads: &[Scorer::READ],
        writes: &[],
    });
    let (registry, world, outcome) = resolve_one(folded_record::<Alpha>("test_game::Alpha", &folded));
    outcome.expect("a read call type resolves");

    let access = resolved(&registry, "test_game::Alpha");
    let mut expected = Access::new();
    expected.add_component_write(script_cid(&registry, "test_game::Alpha"));
    expected.add_component_read(cid(&world, "Position"));
    expected.add_resource_read(TypeId::of::<TimeRes>());
    assert_eq!(access.component_reads(), expected.component_reads());
    assert_eq!(access.component_writes(), expected.component_writes());
    assert_eq!(access.resource_reads(), expected.resource_reads());
    assert!(access.resource_writes().is_empty());
}

#[test]
fn a_write_call_type_resolves_to_its_reads_and_writes() {
    let folded = folded!(AccessDeclaration {
        lists: NONE,
        claims: &[],
        reads: &[Scorer::READ, Walker::READ],
        writes: &[Walker::WRITE],
    });
    let (registry, world, outcome) = resolve_one(folded_record::<Alpha>("test_game::Alpha", &folded));
    outcome.expect("a write call type resolves");

    let access = resolved(&registry, "test_game::Alpha");
    let mut expected = Access::new();
    expected.add_component_write(script_cid(&registry, "test_game::Alpha"));
    expected.add_component_write(cid(&world, "Position"));
    expected.add_component_write(cid(&world, "Velocity"));
    expected.add_resource_read(TypeId::of::<TimeRes>());
    expected.add_resource_read(TypeId::of::<ScoreRes>());
    expected.add_event_read(TypeId::of::<Bumped>());
    assert_eq!(access.component_reads(), expected.component_reads());
    assert_eq!(access.component_writes(), expected.component_writes());
    assert_eq!(access.resource_reads(), expected.resource_reads());
    assert!(access.resource_writes().is_empty());
    assert_eq!(access.event_reads(), expected.event_reads());
}

#[test]
fn a_written_read_of_a_name_a_call_type_writes_is_refused_at_resolution() {
    let folded = folded!(AccessDeclaration {
        lists: [&["Position"], &[], &[], &[], &[]],
        claims: &[],
        reads: &[Walker::READ],
        writes: &[Walker::WRITE],
    });
    assert_eq!(folded.0[0], ["Position"]);

    let (_, _, outcome) = resolve_one(folded_record::<Alpha>("test_game::Alpha", &folded));
    assert_eq!(
        outcome,
        Err(AccessResolveError::ComponentReadWriteConflict {
            script: "test_game::Alpha".to_owned(),
            name: "Position".to_owned(),
        })
    );
}

#[test]
fn a_call_claim_whose_layout_is_not_the_hosts_fails_resolution() {
    let folded = folded!(AccessDeclaration {
        lists: NONE,
        claims: &[],
        reads: &[Skewed::READ],
        writes: &[],
    });

    let (_, _, outcome) = resolve_one(folded_record::<Alpha>("test_game::Alpha", &folded));
    assert_eq!(
        outcome,
        Err(AccessResolveError::LayoutMismatch {
            script: "test_game::Alpha".to_owned(),
            axis: AccessAxis::ResourceRead,
            name: "TimeRes".to_owned(),
            declared_size: size_of::<u64>(),
            declared_align: align_of::<u64>(),
            host_size: size_of::<TimeRes>(),
            host_align: align_of::<TimeRes>(),
        })
    );
}

#[test]
#[should_panic(expected = "a call type's `READ` claims a write: `call_read(..)` grants reads alone")]
fn a_write_among_a_call_types_reads_is_refused() {
    let declaration = AccessDeclaration {
        lists: NONE,
        claims: &[],
        reads: &[Scorer::WRITE],
        writes: &[],
    };
    declaration.claims_len();
}

#[test]
#[should_panic(expected = "the declared call types reach nothing, which would leave the script exclusive")]
fn call_types_that_reach_nothing_are_refused() {
    let declaration = AccessDeclaration {
        lists: NONE,
        claims: &[],
        reads: &[Inert::READ],
        writes: &[],
    };
    declaration.list_len(CLAIM_AXIS_COMPONENT_READ);
}

#[test]
fn call_types_that_reach_nothing_beside_a_written_name_fold_to_it() {
    let (lists, claims) = folded!(AccessDeclaration {
        lists: [&["Position"], &[], &[], &[], &[]],
        claims: &[],
        reads: &[Inert::READ],
        writes: &[Inert::WRITE],
    });

    assert_eq!(lists, [vec!["Position"], vec![], vec![], vec![], vec![]]);
    assert!(claims.is_empty());
}

#[test]
#[should_panic(expected = "a call type claims an unknown access axis")]
fn a_call_claim_on_an_unknown_axis_is_refused() {
    let declaration = AccessDeclaration {
        lists: NONE,
        claims: &[],
        reads: &[OffAxis::READ],
        writes: &[OffAxis::WRITE],
    };
    declaration.list_len(CLAIM_AXIS_RESOURCE_WRITE);
}

#[test]
#[should_panic(expected = "an access list's length is its `list_len`")]
fn a_list_of_another_length_is_refused() {
    let declaration = AccessDeclaration {
        lists: NONE,
        claims: &[],
        reads: &[Scorer::READ],
        writes: &[],
    };
    let _: [&str; 2] = declaration.list(CLAIM_AXIS_RESOURCE_READ);
}

#[test]
#[should_panic(expected = "the claim list's length is its `claims_len`")]
fn a_claim_list_of_another_length_is_refused() {
    let declaration = AccessDeclaration {
        lists: NONE,
        claims: &[],
        reads: &[Scorer::READ],
        writes: &[],
    };
    let _: [LayoutClaim; 3] = declaration.claims();
}
