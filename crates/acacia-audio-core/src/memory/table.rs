use std::borrow::Borrow;
use std::ops::{Index, IndexMut};

use crate::memory::vector::{DspVec, Growth, Insertion};
use crate::{AudioError, AudioMemory};

/// Ordered control-thread records with transactional, budgeted growth.
pub struct Table<K, V>(DspVec<(K, V)>);

impl<K, V> Default for Table<K, V> {
    fn default() -> Self {
        Self(DspVec::default())
    }
}

impl<K, V> Table<K, V> {
    /// Keep slots admitted while a controller temporarily extracts a record.
    pub fn retaining_capacity() -> Self {
        Self(DspVec::retaining_capacity())
    }

    fn position<Q: Ord + ?Sized>(&self, key: &Q) -> Result<usize, usize>
    where
        K: Borrow<Q>,
    {
        self.0
            .binary_search_by(|(candidate, _)| candidate.borrow().cmp(key))
    }

    pub fn get<Q: Ord + ?Sized>(&self, key: &Q) -> Option<&V>
    where
        K: Borrow<Q>,
    {
        self.position(key).ok().map(|index| &self.0[index].1)
    }

    pub fn get_mut<Q: Ord + ?Sized>(&mut self, key: &Q) -> Option<&mut V>
    where
        K: Borrow<Q>,
    {
        self.position(key).ok().map(|index| &mut self.0[index].1)
    }

    pub fn contains_key<Q: Ord + ?Sized>(&self, key: &Q) -> bool
    where
        K: Borrow<Q>,
    {
        self.position(key).is_ok()
    }

    pub fn prepare_insert<Q: Ord + ?Sized>(
        &mut self,
        key: &Q,
        memory: &AudioMemory,
    ) -> Result<Insertion<'_, (K, V)>, AudioError>
    where
        K: Borrow<Q>,
    {
        let index = self.position(key).expect_err("new control record");
        self.0.prepare_insert(index, 1, memory)
    }

    pub fn remove<Q: Ord + ?Sized>(&mut self, key: &Q) -> Option<V>
    where
        K: Borrow<Q>,
    {
        self.position(key).ok().map(|index| self.0.remove(index).1)
    }

    pub fn prepare_growth(
        &self,
        count: usize,
        memory: &AudioMemory,
    ) -> Result<Growth<(K, V)>, AudioError> {
        self.0.prepare_growth(count, memory)
    }

    pub fn commit_growth(&mut self, growth: Growth<(K, V)>) {
        self.0.commit_growth(growth);
    }

    pub fn install_growth(&mut self, growth: Growth<(K, V)>) -> Option<Self> {
        self.0.install_growth(growth).map(Self)
    }

    pub fn rollback_growth(&mut self, previous: Self) {
        self.0.rollback_growth(previous.0);
    }

    pub fn replace_or_insert_reserved(&mut self, key: K, value: V) -> Option<V>
    where
        K: Ord,
    {
        if let Some(previous) = self.get_mut(&key) {
            Some(std::mem::replace(previous, value))
        } else {
            self.insert_reserved(key, value);
            None
        }
    }

    pub fn insert_reserved(&mut self, key: K, value: V)
    where
        K: Ord,
    {
        let index = self.position(&key).expect_err("new control record");
        self.0.insert_reserved(index, (key, value));
    }

    pub fn retain(&mut self, mut keep: impl FnMut(&K, &mut V) -> bool) {
        self.0.retain(|(key, value)| keep(key, value));
    }

    pub fn clear(&mut self) {
        self.0.retain(|_| false);
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = (&K, &mut V)> {
        self.0.iter_mut().map(|(key, value)| (&*key, value))
    }

    pub fn iter(&self) -> impl DoubleEndedIterator<Item = (&K, &V)> {
        self.0.iter().map(|(key, value)| (key, value))
    }

    pub fn range_from<Q: Ord + ?Sized>(&self, key: &Q) -> impl Iterator<Item = (&K, &V)>
    where
        K: Borrow<Q>,
    {
        let index = self.position(key).unwrap_or_else(|index| index);
        self.0[index..].iter().map(|(key, value)| (key, value))
    }

    pub fn keys(&self) -> impl Iterator<Item = &K> {
        self.0.iter().map(|(key, _)| key)
    }

    pub fn range_before<Q: Ord + ?Sized>(
        &self,
        key: &Q,
    ) -> impl DoubleEndedIterator<Item = (&K, &V)>
    where
        K: Borrow<Q>,
    {
        let index = self.position(key).unwrap_or_else(|index| index);
        self.0[..index].iter().map(|(key, value)| (key, value))
    }

    pub fn values_mut(&mut self) -> impl Iterator<Item = &mut V> {
        self.0.iter_mut().map(|(_, value)| value)
    }

    pub fn values(&self) -> impl Iterator<Item = &V> {
        self.0.iter().map(|(_, value)| value)
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl<K, V, Q: Ord + ?Sized> Index<&Q> for Table<K, V>
where
    K: Borrow<Q>,
{
    type Output = V;
    fn index(&self, key: &Q) -> &V {
        self.get(key).expect("retained control record")
    }
}

impl<K, V, Q: Ord + ?Sized> IndexMut<&Q> for Table<K, V>
where
    K: Borrow<Q>,
{
    fn index_mut(&mut self, key: &Q) -> &mut V {
        self.get_mut(key).expect("retained control record")
    }
}
