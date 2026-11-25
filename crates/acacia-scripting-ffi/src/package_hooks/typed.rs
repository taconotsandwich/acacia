use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};

type Values = HashMap<TypeId, Box<dyn Any + Send + Sync>>;

pub(crate) struct TypedRegistry {
    values: OnceLock<RwLock<Values>>,
}

impl TypedRegistry {
    pub(crate) const fn new() -> Self {
        Self {
            values: OnceLock::new(),
        }
    }

    fn values(&self) -> &RwLock<Values> {
        self.values.get_or_init(RwLock::default)
    }

    pub(crate) fn register<T: Copy + Send + Sync + 'static>(&self, value: T) {
        self.values()
            .write()
            .expect("typed hook registry poisoned")
            .entry(TypeId::of::<T>())
            .or_insert_with(|| Box::new(value));
    }

    pub(crate) fn get<T: Copy + Send + Sync + 'static>(&self) -> Option<T> {
        self.values()
            .read()
            .expect("typed hook registry poisoned")
            .get(&TypeId::of::<T>())
            .and_then(|value| value.downcast_ref::<T>())
            .copied()
    }
}
