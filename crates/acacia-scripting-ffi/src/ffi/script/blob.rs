use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world, write_world};
use acacia_scripting_core::script_host::ScriptTypeId;
use acacia_scripting_core::script_type_map::ScriptTypeMap;
use acacia_scripting_core::{FfiEntity, FfiScriptTypeId, StatusCode};

/// Result of [`acacia_script_get_blob_ptr`]: a raw view onto a script
/// instance's ECS-backed field blob, plus the structural epoch it was valid
/// against.
///
/// `#[repr(C)]` with natural padding, matching the managed `ScriptBlobView`
/// (`{ IntPtr Base; uint Len; ulong Epoch; }`, `LayoutKind.Sequential`): `base`
/// at offset 0, `len` at 8, `epoch` at 16 on a 64-bit target. On a 32-bit
/// target both sides collapse to `{ base@0, len@4, epoch@8 }` because the
/// pointer and `Len` are each 4 bytes, so the layouts stay in agreement without
/// an explicit padding field.
///
/// On any error path the whole view is zeroed (`base` null, `len` 0, `epoch`
/// 0), so a caller that ignores the [`StatusCode`] still observes a null
/// pointer it must not dereference.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct FfiScriptBlobView {
    /// Base pointer of the field blob region, or null on error. Valid only
    /// while `acacia_world_structural_epoch()` still equals `epoch`.
    pub base: *mut u8,
    /// Byte length of the blob region (the aligned total blob size).
    pub len: u32,
    /// The world's structural epoch at the moment the pointer was taken.
    pub epoch: u64,
}

impl FfiScriptBlobView {
    /// The zeroed "no blob" view written on every error path.
    #[inline]
    fn empty() -> Self {
        Self {
            base: std::ptr::null_mut(),
            len: 0,
            epoch: 0,
        }
    }
}

/// Return the ambient world's structural epoch, or `0` when no world pointer is
/// installed on this thread (e.g. called off the main scripting thread).
///
/// This is the cheap check the managed field-blob cache polls every access: if
/// the epoch still matches the one cached alongside the pointer, the pointer is
/// still valid and no FFI round-trip through [`acacia_script_get_blob_ptr`] is
/// needed. A return of `0` is deliberately indistinguishable from a brand-new
/// world that has performed no structural ops; it is not an error signal.
/// [`acacia_script_get_blob_ptr`] remains the authoritative validity gate --
/// the cache re-fetches on any epoch change and that call reports the real
/// failure (dead entity, detached script, no world) precisely.
#[no_mangle]
pub extern "C" fn acacia_world_structural_epoch() -> u64 {
    read_world(|world| world.structural_epoch()).unwrap_or(0)
}

/// Fetch a raw pointer to a script instance's ECS-backed field blob, together
/// with its byte length and the structural epoch the pointer is valid against.
///
/// The blob is keyed by `(entity, type_id)`: `type_id` resolves through
/// [`ScriptTypeMap`] to the dynamic `ComponentTypeId` that stores this script
/// type's field blob, and the pointer is read from that component's column on
/// `entity`. All three outputs are delivered in a single call via `out_view` so
/// the caller never observes a pointer without its matching epoch.
///
/// Failure modes leave `*out_view` zeroed and return:
/// - [`StatusCode::InvalidArgument`] if `out_view` is null;
/// - [`StatusCode::EntityDead`] if `entity` is not alive;
/// - [`StatusCode::ScriptNotFound`] if `type_id` is not a registered script type;
/// - [`StatusCode::ComponentNotFound`] if the script type has no field blob, or
///   the blob component is not present on `entity` (script not attached / detached);
/// - [`StatusCode::InternalError`] if no world pointer is installed on this thread.
///
/// # Safety
///
/// `out_view` must be null or point to a writable [`FfiScriptBlobView`]. On
/// success the returned `base` pointer is valid only until the next structural
/// world mutation; the caller must re-fetch whenever
/// [`acacia_world_structural_epoch`] no longer equals the returned `epoch`.
#[no_mangle]
pub unsafe extern "C" fn acacia_script_get_blob_ptr(
    entity: FfiEntity,
    type_id: FfiScriptTypeId,
    out_view: *mut FfiScriptBlobView,
) -> StatusCode {
    if out_view.is_null() {
        set_last_error("out_view pointer is null");
        return StatusCode::InvalidArgument;
    }
    // Establish the zeroed baseline first: every early return below leaves a
    // well-defined (null, 0, 0) view the managed side treats as "do not use".
    unsafe {
        out_view.write(FfiScriptBlobView::empty());
    }

    let resolved = write_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return Err(StatusCode::EntityDead);
        }

        let tid = ScriptTypeId::from(type_id);

        // Resolve the blob component id and its length up front as owned Copy
        // values so the immutable ScriptTypeMap borrow is released before the
        // mutable `get_component_ptr_mut_by_id` call below.
        let (blob_comp_id, blob_len) = {
            let stm = match world.get_resource::<ScriptTypeMap>() {
                Some(m) => m,
                None => {
                    set_last_error("script type not registered");
                    return Err(StatusCode::ScriptNotFound);
                }
            };
            if stm.component_id(tid).is_none() {
                set_last_error("script type not registered");
                return Err(StatusCode::ScriptNotFound);
            }
            match stm.field_blob_component_id(tid) {
                Some(cid) => (cid, stm.field_blob_size(tid)),
                None => {
                    set_last_error("script type has no field blob");
                    return Err(StatusCode::ComponentNotFound);
                }
            }
        };

        let ptr = match unsafe { world.get_component_ptr_mut_by_id(e, blob_comp_id) } {
            Some(p) => p,
            None => {
                set_last_error("script field blob is not present on this entity");
                return Err(StatusCode::ComponentNotFound);
            }
        };

        Ok((ptr, blob_len, world.structural_epoch()))
    });

    match resolved {
        Some(Ok((ptr, len, epoch))) => {
            unsafe {
                out_view.write(FfiScriptBlobView {
                    base: ptr,
                    len: len as u32,
                    epoch,
                });
            }
            StatusCode::Ok
        }
        Some(Err(status)) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}
