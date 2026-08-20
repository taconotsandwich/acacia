use acacia_ecs::resource::Resource;

/// Callback to load a data asset in C#.
/// Parameters: (asset_id_ptr, asset_id_len, type_id, payload_ptr, payload_len) -> status (0 = ok)
pub type DataLoadFn = unsafe extern "C" fn(*const u8, i32, u64, *const u8, i32) -> i32;

/// Callback to evict a cached data asset in C#.
/// Parameters: (asset_id_ptr, asset_id_len) -> status (0 = ok)
pub type DataEvictFn = unsafe extern "C" fn(*const u8, i32) -> i32;

/// Callback to hot-reload a data asset in C#.
/// Parameters: (asset_id_ptr, asset_id_len, payload_ptr, payload_len) -> status (0 = ok)
pub type DataReloadFn = unsafe extern "C" fn(*const u8, i32, *const u8, i32) -> i32;

/// Holds managed-side callback function pointers for data asset operations.
pub struct DataDispatcher {
    pub load: Option<DataLoadFn>,
    pub evict: Option<DataEvictFn>,
    pub reload: Option<DataReloadFn>,
}

impl DataDispatcher {
    pub fn new() -> Self {
        Self {
            load: None,
            evict: None,
            reload: None,
        }
    }
}

impl Default for DataDispatcher {
    fn default() -> Self {
        Self::new()
    }
}

impl Resource for DataDispatcher {}

#[cfg(test)]
#[path = "tests/data_dispatch/mod.rs"]
mod tests;
