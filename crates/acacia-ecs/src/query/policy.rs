use acacia_core::ComponentTypeId;
use smallvec::SmallVec;

use crate::archetype::{ActivityBits, ArchetypeTable};

/// Which entities a lookup sees, for APIs that choose rows without a
/// type parameter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ActivityPolicy {
    /// Only rows active in the hierarchy, and only their enabled components.
    Active,
    /// Every live row.
    IncludeInactive,
}

/// Activity of a row visited under [`IncludeInactive`]: `Inactive` exactly
/// when [`Active`] would skip it, because the entity is inactive in the
/// hierarchy or a component the query requires is disabled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Activity {
    Active,
    Inactive,
}

impl Activity {
    pub fn is_active(self) -> bool {
        self == Self::Active
    }
}

/// Which rows an iteration visits. Every query names one: [`Active`] for
/// per-frame work, [`IncludeInactive`] for bookkeeping that must see every
/// entity.
#[diagnostic::on_unimplemented(
    message = "queries must name an activity policy: Active or IncludeInactive",
    label = "not an activity policy"
)]
pub trait QueryPolicy: crate::engine::QueryPolicySeal + 'static {}

/// Policy: only entities active in the hierarchy, and only their enabled
/// components. A disabled component counts as absent.
pub struct Active;

impl crate::engine::QueryPolicySeal for Active {
    const KIND: ActivityPolicy = ActivityPolicy::Active;

    type Item<I> = I;

    fn item<I>(_active: bool, item: I) -> I {
        item
    }
}

impl QueryPolicy for Active {}

#[expect(
    clippy::from_over_into,
    reason = "`From` would name this engine type on the script type `ActivityPolicy`"
)]
impl Into<ActivityPolicy> for Active {
    fn into(self) -> ActivityPolicy {
        ActivityPolicy::Active
    }
}

/// Policy: every live entity, tagged with its [`Activity`].
pub struct IncludeInactive;

impl crate::engine::QueryPolicySeal for IncludeInactive {
    const KIND: ActivityPolicy = ActivityPolicy::IncludeInactive;

    type Item<I> = (Activity, I);

    fn item<I>(active: bool, item: I) -> (Activity, I) {
        let activity = if active { Activity::Active } else { Activity::Inactive };
        (activity, item)
    }
}

impl QueryPolicy for IncludeInactive {}

#[expect(
    clippy::from_over_into,
    reason = "`From` would name this engine type on the script type `ActivityPolicy`"
)]
impl Into<ActivityPolicy> for IncludeInactive {
    fn into(self) -> ActivityPolicy {
        ActivityPolicy::IncludeInactive
    }
}

/// Which rows of one table are active for a query: the row is active in the
/// hierarchy and every component the query requires is enabled.
pub(crate) struct RowGate<'w> {
    self_disabled: bool,
    rows: &'w ActivityBits,
    components: SmallVec<[&'w ActivityBits; 4]>,
}

impl<'w> RowGate<'w> {
    pub(crate) fn new(table: &'w ArchetypeTable, required: &[ComponentTypeId]) -> Self {
        Self {
            self_disabled: table.is_self_disabled(),
            rows: table.activity(),
            components: required
                .iter()
                .filter(|component| table.component_is_enableable(**component))
                .map(|component| {
                    table
                        .change_trackers(*component)
                        .expect("query matched a table without a required column")
                        .activity()
                })
                .collect(),
        }
    }

    /// Active rows in one 64-row chunk. Combine the required columns once
    /// for the chunk instead of walking them again for every row.
    pub(crate) fn active_mask(&self, chunk: usize) -> u64 {
        if self.self_disabled {
            return 0;
        }
        self.components
            .iter()
            .fold(!self.rows.inactive_word(chunk), |mask, component| {
                mask & !component.inactive_word(chunk)
            })
    }
}

/// Whether `P` visits tables of `table`'s kind at all.
pub(crate) fn policy_matches_table<P: QueryPolicy>(table: &ArchetypeTable) -> bool {
    P::KIND == ActivityPolicy::IncludeInactive || !table.is_self_disabled()
}

#[cfg(kani)]
#[path = "../proofs/policy.rs"]
mod proofs;
