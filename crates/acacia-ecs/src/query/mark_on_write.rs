use core::marker::PhantomData;
use core::ops::{Deref, DerefMut};

use super::access::Access;
use super::fetch::{RequiredComponents, RowMark, WorldQuery, WriteFetch, WriteGuard};
use super::policy::ActivityPolicyKind;
use crate::archetype::ArchetypeTable;
use crate::change_detection::ChangeCursor;
use crate::component::Component;

/// Exclusive access to `T` that marks a row changed on its first write.
///
/// `&mut T` marks every row it fetches. A system that visits rows it may
/// leave as they are takes `Mut<T>` instead, so the rows it only reads stay
/// unchanged for change filters and transform propagation.
pub struct Mut<T>(PhantomData<fn() -> T>);

/// One row's `T` from a [`Mut`] term. Reading leaves the row unchanged; the
/// first write through it marks the row changed.
pub struct MutRef<'q, T> {
    value: &'q mut T,
    mark: Option<RowMark<'q>>,
}

impl<T> Deref for MutRef<'_, T> {
    type Target = T;

    fn deref(&self) -> &T {
        self.value
    }
}

impl<T> DerefMut for MutRef<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        if let Some(mark) = self.mark.take() {
            mark.mark();
        }
        self.value
    }
}

impl<T: Component> WorldQuery for Mut<T> {
    type Guard<'w> = WriteGuard<'w, T>;
    type Fetch<'q> = WriteFetch<'q, T>;
    type Item<'q> = MutRef<'q, T>;

    fn update_access(access: &mut Access) {
        <&mut T as WorldQuery>::update_access(access);
    }

    fn matches_archetype(table: &ArchetypeTable) -> bool {
        <&mut T as WorldQuery>::matches_archetype(table)
    }

    fn required_components(out: &mut RequiredComponents) {
        <&mut T as WorldQuery>::required_components(out);
    }

    fn init_guard(
        table: &ArchetypeTable,
        write_cursor: ChangeCursor,
        policy: ActivityPolicyKind,
    ) -> Self::Guard<'_> {
        <&mut T as WorldQuery>::init_guard(table, write_cursor, policy)
    }

    fn fetch_mut<'q, 'w: 'q>(guard: &'q mut Self::Guard<'w>) -> Self::Fetch<'q> {
        <&mut T as WorldQuery>::fetch_mut(guard)
    }

    fn split_fetch<'q>(
        fetch: Self::Fetch<'q>,
        left_len: usize,
    ) -> (Self::Fetch<'q>, Self::Fetch<'q>) {
        <&mut T as WorldQuery>::split_fetch(fetch, left_len)
    }

    fn fetch<'q>(fetch: &mut Self::Fetch<'q>, row: usize) -> Self::Item<'q> {
        let (value, mark) = fetch.take(row);
        MutRef {
            value,
            mark: Some(mark),
        }
    }
}

#[cfg(test)]
#[path = "../tests/query/mark_on_write/mod.rs"]
mod tests;
