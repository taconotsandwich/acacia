use acacia_ecs::tags::LayerNames;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::read_world;

fn with_layer_names<T>(f: impl FnOnce(&LayerNames) -> T) -> Option<T> {
    read_world(|world| {
        if let Some(names) = world.get_resource::<LayerNames>() {
            f(names)
        } else {
            f(&LayerNames::default())
        }
    })
}

/// Look up a layer index by name.
///
/// Returns the layer index (0..31) if found, or -1 if no layer with that
/// name exists.
///
/// # Safety
///
/// `name_ptr` must point to `name_len` bytes of valid UTF-8.
#[no_mangle]
pub unsafe extern "C" fn acacia_layer_get_by_name(name_ptr: *const u8, name_len: i32) -> i32 {
    if name_ptr.is_null() || name_len < 0 {
        return -1;
    }
    let Ok(name) =
        std::str::from_utf8(unsafe { std::slice::from_raw_parts(name_ptr, name_len as usize) })
    else {
        return -1;
    };
    with_layer_names(|names| names.index_of(name).map(i32::from).unwrap_or(-1)).unwrap_or_else(
        || {
            set_last_error("no world pointer set");
            -2
        },
    )
}

/// Get the name of a layer by index.
///
/// Returns the number of UTF-8 bytes written on success. Returns 0 if the
/// layer has no name or the index is out of range. If `out_buf` is null or
/// too small, returns the negated required byte length.
///
/// # Safety
///
/// `out_buf` must point to at least `buf_len` writable bytes, or be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_layer_get_name(layer: i32, out_buf: *mut u8, buf_len: i32) -> i32 {
    if !(0..32).contains(&layer) || buf_len < 0 {
        return 0;
    }
    with_layer_names(|names| {
        let Some(name) = names.get(layer as u8) else {
            return 0;
        };
        let bytes = name.as_bytes();
        if out_buf.is_null() || (buf_len as usize) < bytes.len() {
            return -(bytes.len() as i32);
        }
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf, bytes.len());
        }
        bytes.len() as i32
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        i32::MIN
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_ecs::World;
    use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};

    #[test]
    fn default_layer_name_round_trip() {
        let mut world = World::new();
        world.insert_resource(LayerNames::default());
        set_world_ptr(&mut world as *mut World);

        let name = b"Default";
        let layer = unsafe { acacia_layer_get_by_name(name.as_ptr(), name.len() as i32) };
        assert_eq!(layer, 0);

        let mut buf = [0u8; 16];
        let len = unsafe { acacia_layer_get_name(0, buf.as_mut_ptr(), buf.len() as i32) };
        assert_eq!(len, 7);
        assert_eq!(&buf[..len as usize], b"Default");

        clear_world_ptr();
    }

    #[test]
    fn custom_layer_name_round_trip() {
        let mut world = World::new();
        let mut names = LayerNames::default();
        names.set(5, "Gameplay");
        world.insert_resource(names);
        set_world_ptr(&mut world as *mut World);

        let name = b"Gameplay";
        let layer = unsafe { acacia_layer_get_by_name(name.as_ptr(), name.len() as i32) };
        assert_eq!(layer, 5);

        clear_world_ptr();
    }
}
