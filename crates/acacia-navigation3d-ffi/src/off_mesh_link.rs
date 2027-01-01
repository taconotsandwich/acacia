//! The authored links behind `OffMeshLink.cs`.

use acacia_core::{Entity, Vector3};
use acacia_ffi_abi::{In, Out, required, utf8};
use acacia_navigation::area::NavAreaId;
use acacia_navigation_ffi::component::{read_list, read_settings};
use acacia_navigation3d::OffMeshLink;
use acacia_scripting_core::checked_write::write_component;
use acacia_scripting_core::{FfiEntity, StatusCode, report};

use crate::agent::{FfiOffMeshLinkData, vec3_from_ffi, vec3_to_ffi};

const OVERLAY_KEY: &str = "OffMeshLink";
const MISSING_LINK: &str = "entity has no OffMeshLink";

/// The link without its tag, whose length is in `tag_len`.
pub(crate) fn link_to_ffi(link: &OffMeshLink) -> FfiOffMeshLinkData {
    FfiOffMeshLinkData {
        start: vec3_to_ffi(link.start()),
        end: vec3_to_ffi(link.end()),
        bidirectional: link.bidirectional() as u8,
        area: link.area().value(),
        _pad0: 0,
        _pad1: 0,
        width: link.width(),
        tag_len: link.tag().len() as u32,
    }
}

/// Sets what differs from the link, so a value a file brought in out of range
/// refuses only a write of that value.
pub(crate) fn write_link(link: &mut OffMeshLink, data: &FfiOffMeshLinkData, tag: &str) -> Result<(), String> {
    let ends: [Vector3; 2] = [vec3_from_ffi(data.start), vec3_from_ffi(data.end)];
    if ends[0] != link.start() {
        link.set_start(ends[0]).map_err(|error| error.to_string())?;
    }
    if ends[1] != link.end() {
        link.set_end(ends[1]).map_err(|error| error.to_string())?;
    }
    if data.width != link.width() {
        link.set_width(data.width).map_err(|error| error.to_string())?;
    }
    link.set_area(NavAreaId::new(data.area).map_err(|error| error.to_string())?);
    link.set_bidirectional(data.bidirectional != 0);
    if tag != link.tag() {
        link.set_tag(tag.to_owned());
    }
    Ok(())
}

/// Copy the entity's OffMeshLink into `out`, its tag apart.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_off_mesh_link_get(entity: FfiEntity, out: Out<'_, FfiOffMeshLinkData>) -> StatusCode {
    acacia_ffi_abi::guard(|| read_settings(entity, OVERLAY_KEY, MISSING_LINK, out, link_to_ffi))
}

/// Copy the UTF-8 tag of the entity's OffMeshLink into `out_tag` and its length
/// into `out_required`.
///
/// # Safety
///
/// `out_tag` points to `out_capacity` writable bytes, or is null to ask only
/// for the length.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_nav_off_mesh_link_get_tag(
    entity: FfiEntity,
    out_tag: *mut u8,
    out_capacity: u32,
    out_required: Out<'_, u32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let read = |link: &OffMeshLink| link.tag().as_bytes().to_vec();
        // SAFETY: the caller's contract for `out_tag` is the one `read_list` asks for.
        unsafe {
            read_list(
                entity,
                OVERLAY_KEY,
                MISSING_LINK,
                out_tag,
                out_capacity,
                out_required,
                read,
            )
        }
    })
}

/// Overwrite the entity's OffMeshLink with the value at `data`, whose tag is
/// the `tag_len` bytes at `tag`, or change nothing when a value is out of its
/// range.
///
/// # Safety
///
/// `tag` points to the `tag_len` readable UTF-8 bytes `data` counts, or that
/// count is zero.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_nav_off_mesh_link_set(
    entity: FfiEntity,
    data: In<'_, FfiOffMeshLinkData>,
    tag: *const u8,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let data = match required(data) {
            Ok(data) => *data,
            Err(err) => return report("data", err),
        };
        let tag = if data.tag_len == 0 {
            String::new()
        } else {
            // SAFETY: C# passes `tag` as `tag_len` readable bytes.
            match unsafe { utf8(tag, data.tag_len) } {
                Ok(tag) => tag.to_owned(),
                Err(err) => return report("tag", err),
            }
        };
        write_component::<OffMeshLink, _, _>(
            Entity::from(entity),
            OVERLAY_KEY,
            MISSING_LINK,
            |current| {
                let mut next = current.clone();
                write_link(&mut next, &data, &tag).map(|()| next)
            },
            |link, next| *link = next,
        )
    })
}
