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
mod tests {
    use super::*;

    #[test]
    fn dispatcher_starts_with_all_none() {
        let d = DataDispatcher::new();
        assert!(d.load.is_none());
        assert!(d.evict.is_none());
        assert!(d.reload.is_none());
    }

    #[test]
    fn dispatcher_default_matches_new() {
        let d: DataDispatcher = Default::default();
        assert!(d.load.is_none());
        assert!(d.evict.is_none());
        assert!(d.reload.is_none());
    }

    #[test]
    fn dispatcher_can_set_callbacks() {
        unsafe extern "C" fn dummy_load(_: *const u8, _: i32, _: u64, _: *const u8, _: i32) -> i32 {
            0
        }
        unsafe extern "C" fn dummy_evict(_: *const u8, _: i32) -> i32 {
            0
        }

        let mut d = DataDispatcher::new();
        d.load = Some(dummy_load);
        d.evict = Some(dummy_evict);

        assert!(d.load.is_some());
        assert!(d.evict.is_some());
    }
}
