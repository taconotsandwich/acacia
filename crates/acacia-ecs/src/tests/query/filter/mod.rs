use acacia_core::ArchetypeId;

use super::*;
use crate::change_detection::ChangeCursor;

struct Eligible;
struct Ineligible;

impl QueryFilter for Eligible {
    type Fetch<'w> = ();

    fn matches_archetype(_table: &ArchetypeTable) -> bool {
        true
    }

    fn init_fetch(_table: &ArchetypeTable) -> Self::Fetch<'_> {}

    fn matches_chunk(_fetch: &Self::Fetch<'_>, _chunk: usize, _read: ChangeRead) -> bool {
        true
    }
}

impl QueryFilter for Ineligible {
    type Fetch<'w> = ();

    fn matches_archetype(_table: &ArchetypeTable) -> bool {
        true
    }

    fn init_fetch(_table: &ArchetypeTable) -> Self::Fetch<'_> {}

    fn matches_chunk(_fetch: &Self::Fetch<'_>, _chunk: usize, _read: ChangeRead) -> bool {
        false
    }
}

#[test]
fn tuple_chunk_eligibility_is_a_conjunction() {
    let archetypes = crate::archetype::Archetypes::new();
    let table = archetypes.get(ArchetypeId::EMPTY);
    let read = ChangeRead::new(ChangeCursor::START, ChangeCursor::START);
    let eligible = <(Eligible, Eligible)>::init_fetch(table);
    let left_ineligible = <(Eligible, Ineligible)>::init_fetch(table);
    let right_ineligible = <(Ineligible, Eligible)>::init_fetch(table);

    assert!(<(Eligible, Eligible)>::matches_chunk(&eligible, 0, read));
    assert!(!<(Eligible, Ineligible)>::matches_chunk(
        &left_ineligible,
        0,
        read
    ));
    assert!(!<(Ineligible, Eligible)>::matches_chunk(
        &right_ineligible,
        0,
        read
    ));
}
