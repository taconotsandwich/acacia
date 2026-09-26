use crate::archetype::{ArchetypeTable, RowActivity};

/// Runtime form of an [`ActivityPolicy`], for APIs that choose rows without a
/// type parameter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActivityPolicyKind {
    /// Only rows active in the hierarchy.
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

/// Activity in the hierarchy of a row visited under [`IncludeInactive`].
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

    type Fetch<'w>: Copy + Send + Sync;
    /// What iteration yields for a row whose query item is `I`.
    type Item<I>;

    fn matches_table(table: &ArchetypeTable) -> bool;

    fn init_fetch(table: &ArchetypeTable) -> Self::Fetch<'_>;

    /// Returning false skips every row in the chunk.
    fn matches_chunk(fetch: Self::Fetch<'_>, chunk: usize) -> bool;

    fn matches_row(fetch: Self::Fetch<'_>, row: usize) -> bool;

    fn item<I>(fetch: Self::Fetch<'_>, row: usize, item: I) -> Self::Item<I>;
}

/// Policy: only entities active in the hierarchy.
pub struct Active;

#[derive(Clone, Copy)]
pub struct ActiveFetch<'w> {
    activity: &'w RowActivity,
}

impl ActivityPolicy for Active {
    const KIND: ActivityPolicyKind = ActivityPolicyKind::Active;

    type Fetch<'w> = ActiveFetch<'w>;
    type Item<I> = I;

    fn matches_table(table: &ArchetypeTable) -> bool {
        !table.is_self_disabled()
    }

    fn init_fetch(table: &ArchetypeTable) -> Self::Fetch<'_> {
        ActiveFetch {
            activity: table.activity(),
        }
    }

    fn matches_chunk(fetch: Self::Fetch<'_>, chunk: usize) -> bool {
        !fetch.activity.chunk_inherited_inactive(chunk)
    }

    fn matches_row(fetch: Self::Fetch<'_>, row: usize) -> bool {
        !fetch.activity.inherited_inactive(row)
    }

    fn item<I>(_fetch: Self::Fetch<'_>, _row: usize, item: I) -> I {
        item
    }
}

/// Policy: every live entity, tagged with its [`Activity`].
pub struct IncludeInactive;

#[derive(Clone, Copy)]
pub struct IncludeInactiveFetch<'w> {
    self_disabled: bool,
    activity: &'w RowActivity,
}

impl ActivityPolicy for IncludeInactive {
    const KIND: ActivityPolicyKind = ActivityPolicyKind::IncludeInactive;

    type Fetch<'w> = IncludeInactiveFetch<'w>;
    type Item<I> = (Activity, I);

    fn matches_table(_table: &ArchetypeTable) -> bool {
        true
    }

    fn init_fetch(table: &ArchetypeTable) -> Self::Fetch<'_> {
        IncludeInactiveFetch {
            self_disabled: table.is_self_disabled(),
            activity: table.activity(),
        }
    }

    fn matches_chunk(_fetch: Self::Fetch<'_>, _chunk: usize) -> bool {
        true
    }

    fn matches_row(_fetch: Self::Fetch<'_>, _row: usize) -> bool {
        true
    }

    fn item<I>(fetch: Self::Fetch<'_>, row: usize, item: I) -> (Activity, I) {
        let activity = if fetch.self_disabled || fetch.activity.inherited_inactive(row) {
            Activity::Inactive
        } else {
            Activity::Active
        };
        (activity, item)
    }
}
