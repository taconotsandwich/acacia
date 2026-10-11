use std::borrow::Borrow;
use std::ops::{Index, IndexMut};

use crate::memory::vector::{DspVec, Insertion};
use crate::{AudioError, AudioMemory};

/// Ordered control-thread records with transactional, budgeted growth.
pub(super) struct Table<K, V>(DspVec<(K, V)>);

impl<K, V> Default for Table<K, V> {
    fn default() -> Self {
        Self(DspVec::default())
    }
}

impl<K, V> Table<K, V> {
    fn position<Q: Ord + ?Sized>(&self, key: &Q) -> Result<usize, usize>
    where
        K: Borrow<Q>,
    {
        self.0
            .binary_search_by(|(candidate, _)| candidate.borrow().cmp(key))
    }

    pub(super) fn get<Q: Ord + ?Sized>(&self, key: &Q) -> Option<&V>
    where
        K: Borrow<Q>,
    {
        self.position(key).ok().map(|index| &self.0[index].1)
    }

    pub(super) fn get_mut<Q: Ord + ?Sized>(&mut self, key: &Q) -> Option<&mut V>
    where
        K: Borrow<Q>,
    {
        self.position(key).ok().map(|index| &mut self.0[index].1)
    }

    pub(super) fn contains_key<Q: Ord + ?Sized>(&self, key: &Q) -> bool
    where
        K: Borrow<Q>,
    {
        self.position(key).is_ok()
    }

    pub(super) fn prepare_insert<Q: Ord + ?Sized>(
        &mut self,
        key: &Q,
        memory: &AudioMemory,
    ) -> Result<Insertion<'_, (K, V)>, AudioError>
    where
        K: Borrow<Q>,
    {
        let index = self.position(key).expect_err("new bank record");
        self.0.prepare_insert(index, 1, memory)
    }

    pub(super) fn remove<Q: Ord + ?Sized>(&mut self, key: &Q) -> Option<V>
    where
        K: Borrow<Q>,
    {
        self.position(key).ok().map(|index| self.0.remove(index).1)
    }

    pub(super) fn iter(&self) -> impl Iterator<Item = (&K, &V)> {
        self.0.iter().map(|(key, value)| (key, value))
    }

    pub(super) fn values(&self) -> impl Iterator<Item = &V> {
        self.0.iter().map(|(_, value)| value)
    }

    pub(super) fn len(&self) -> usize {
        self.0.len()
    }

    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl<K, V, Q: Ord + ?Sized> Index<&Q> for Table<K, V>
where
    K: Borrow<Q>,
{
    type Output = V;
    fn index(&self, key: &Q) -> &V {
        self.get(key).expect("retained bank record")
    }
}

impl<K, V, Q: Ord + ?Sized> IndexMut<&Q> for Table<K, V>
where
    K: Borrow<Q>,
{
    fn index_mut(&mut self, key: &Q) -> &mut V {
        self.get_mut(key).expect("retained bank record")
    }
}
