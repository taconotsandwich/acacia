use std::collections::HashMap;
use std::sync::Arc;

use acacia_gpu::{BufferStore, GpuBufferId};

/// GPU buffers built once per shared asset and destroyed with its last user,
/// each with a value derived while building it.
///
/// Entries are keyed by the asset's `Arc` address and hold the `Arc`, so an
/// address is never reused while its buffer lives.
pub(super) struct SharedBuffers<T: ?Sized, V> {
    entries: HashMap<usize, SharedBuffer<T, V>>,
}

struct SharedBuffer<T: ?Sized, V> {
    _source: Arc<T>,
    handle: GpuBufferId,
    value: V,
    users: usize,
}

impl<T: ?Sized, V: Copy> SharedBuffers<T, V> {
    pub(super) fn new() -> Self {
        Self {
            entries: HashMap::new(),
        }
    }

    /// The buffer for `source`, built by `create` for its first user.
    pub(super) fn acquire(
        &mut self,
        source: &Arc<T>,
        create: impl FnOnce(&T) -> Option<(GpuBufferId, V)>,
    ) -> Option<(GpuBufferId, V)> {
        let key = key(source);
        if let Some(entry) = self.entries.get_mut(&key) {
            entry.users += 1;
            return Some((entry.handle, entry.value));
        }
        let (handle, value) = create(source)?;
        self.entries.insert(
            key,
            SharedBuffer {
                _source: Arc::clone(source),
                handle,
                value,
                users: 1,
            },
        );
        Some((handle, value))
    }

    pub(super) fn release(&mut self, source: &Arc<T>, buffers: &mut BufferStore) {
        let key = key(source);
        let Some(entry) = self.entries.get_mut(&key) else {
            return;
        };
        entry.users -= 1;
        if entry.users == 0 {
            let _ = buffers.destroy(entry.handle);
            self.entries.remove(&key);
        }
    }
}

fn key<T: ?Sized>(source: &Arc<T>) -> usize {
    Arc::as_ptr(source).cast::<()>() as usize
}

#[cfg(test)]
#[path = "../tests/skinned_mesh/shared.rs"]
mod tests;
