use acacia_core::ComponentTypeId;
use smallvec::SmallVec;

use crate::archetype::{ActivityBits, ArchetypeTable};

/// Runtime form of an [`ActivityPolicy`], for APIs that choose rows without a
/// type parameter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActivityPolicyKind {
    /// Only rows active in the hierarchy, and only their enabled components.
    Active,
    /// Every live row.
    IncludeInactive,
}

impl From<Active> for ActivityPolicyKind {
    fn from(_: Active) -> Self {
        Self::Active
    }
}

impl From<IncludeInactive> for ActivityPolicyKind {
    fn from(_: IncludeInactive) -> Self {
        Self::IncludeInactive
    }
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

mod sealed {
    pub trait Sealed {}
    impl Sealed for super::Active {}
    impl Sealed for super::IncludeInactive {}
}

/// Which rows an iteration visits. Every query names one: [`Active`] for
/// per-frame work, [`IncludeInactive`] for bookkeeping that must see every
/// entity.
#[diagnostic::on_unimplemented(
    message = "queries must name an activity policy: Active or IncludeInactive",
    label = "not an activity policy"
)]
pub trait ActivityPolicy: sealed::Sealed + 'static {
    const KIND: ActivityPolicyKind;

    /// What iteration yields for a row whose query item is `I`.
    type Item<I>;

    fn item<I>(active: bool, item: I) -> Self::Item<I>;
}

/// Policy: only entities active in the hierarchy, and only their enabled
/// components. A disabled component counts as absent.
pub struct Active;

impl ActivityPolicy for Active {
    const KIND: ActivityPolicyKind = ActivityPolicyKind::Active;

    type Item<I> = I;

    fn item<I>(_active: bool, item: I) -> I {
        item
    }
}

/// Policy: every live entity, tagged with its [`Activity`].
pub struct IncludeInactive;

impl ActivityPolicy for IncludeInactive {
    const KIND: ActivityPolicyKind = ActivityPolicyKind::IncludeInactive;

    type Item<I> = (Activity, I);

    fn item<I>(active: bool, item: I) -> (Activity, I) {
        let activity = if active {
            Activity::Active
        } else {
            Activity::Inactive
        };
        (activity, item)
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
                .map(|component| {
                    table
                        .change_trackers(*component)
                        .expect("query matched a table without a required column")
                        .activity()
                })
                .collect(),
        }
    }

    /// Whether `P` visits some row of `chunk`.
    pub(crate) fn visits_chunk<P: ActivityPolicy>(&self, chunk: usize) -> bool {
        P::KIND == ActivityPolicyKind::IncludeInactive
            || !(self.self_disabled
                || self.rows.chunk_inactive(chunk)
                || self
                    .components
                    .iter()
                    .any(|component| component.chunk_inactive(chunk)))
    }

    /// Whether `P` visits `row`, and if so whether the row is active.
    pub(crate) fn visit<P: ActivityPolicy>(&self, row: usize) -> Option<bool> {
        let active = !self.self_disabled
            && !self.rows.inactive(row)
            && self
                .components
                .iter()
                .all(|component| !component.inactive(row));
        (active || P::KIND == ActivityPolicyKind::IncludeInactive).then_some(active)
    }
}

/// Whether `P` visits tables of `table`'s kind at all.
pub(crate) fn policy_matches_table<P: ActivityPolicy>(table: &ArchetypeTable) -> bool {
    P::KIND == ActivityPolicyKind::IncludeInactive || !table.is_self_disabled()
}
