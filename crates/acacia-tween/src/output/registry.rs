use std::sync::Mutex;

use super::*;
use hashbrown::HashMap;
use std::sync::{LazyLock, Weak};

static OUTPUTS: LazyLock<Mutex<HashMap<u64, Weak<OutputState>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

pub(crate) fn register(state: &Arc<OutputState>) {
    OUTPUTS
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .insert(state.id, Arc::downgrade(state));
}
pub(crate) fn resolve(id: u64) -> Result<Arc<OutputState>, TweenError> {
    let weak = OUTPUTS
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .get(&id)
        .cloned();
    weak.and_then(|weak| weak.upgrade())
        .ok_or(TweenError::MissingBinding)
}
impl Drop for OutputState {
    fn drop(&mut self) {
        OUTPUTS
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(&self.id);
    }
}
