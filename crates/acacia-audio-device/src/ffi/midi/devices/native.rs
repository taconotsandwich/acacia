use super::*;
use std::sync::Mutex;

pub(super) struct Store(Mutex<Devices>);

impl Store {
    pub fn new() -> Result<Self, StatusCode> {
        Ok(Self(Mutex::default()))
    }
    pub fn with<T>(
        &mut self,
        f: impl FnOnce(&mut Devices) -> Result<T, StatusCode>,
    ) -> Result<T, StatusCode> {
        f(self
            .0
            .get_mut()
            .unwrap_or_else(std::sync::PoisonError::into_inner))
    }
}
