use parking_lot::{
    MappedRwLockReadGuard, MappedRwLockWriteGuard, RwLock, RwLockReadGuard, RwLockWriteGuard,
};

pub type Borrow<'a, T> = MappedRwLockReadGuard<'a, T>;
pub type BorrowMut<'a, T> = MappedRwLockWriteGuard<'a, T>;

pub(crate) struct BorrowCell<T> {
    value: RwLock<T>,
    name: &'static str,
}

impl<T> BorrowCell<T> {
    pub(crate) fn new(value: T) -> Self {
        Self::new_named(value, std::any::type_name::<T>())
    }

    pub(crate) fn new_named(value: T, name: &'static str) -> Self {
        Self {
            value: RwLock::new(value),
            name,
        }
    }

    pub(crate) fn borrow(&self) -> Borrow<'_, T> {
        let guard = self
            .value
            .try_read()
            .unwrap_or_else(|| panic!("{} is already exclusively borrowed", self.name));
        RwLockReadGuard::map(guard, |value| value)
    }

    pub(crate) fn borrow_mut(&self) -> BorrowMut<'_, T> {
        let guard = self
            .value
            .try_write()
            .unwrap_or_else(|| panic!("{} is already borrowed", self.name));
        RwLockWriteGuard::map(guard, |value| value)
    }

    pub(crate) fn get_mut(&mut self) -> &mut T {
        self.value.get_mut()
    }

    pub(crate) fn into_inner(self) -> T {
        self.value.into_inner()
    }

    pub(crate) fn as_ptr(&self) -> *mut T {
        self.value.data_ptr()
    }

    pub(crate) fn name(&self) -> &'static str {
        self.name
    }
}
